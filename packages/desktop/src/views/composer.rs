//! The prompt composer: a port of `packages/web/src/features/conversation/composer.tsx`.
//!
//! Enter sends, and steers during a run; Alt+Enter queues for after the run; Shift+Enter is a
//! newline; Escape stops the run. Up in an empty composer recalls earlier prompts. The text lives in
//! `Drafts`: the input mirrors the open conversation's, and reports every change to it.

mod builtin;
mod completion;
mod references;

use gpui_kit::base::input::{Enter, Escape, IndentInline, MoveDown, MoveUp, OutdentInline};
use gpui_kit::component::attachment::{
    Attachment as AttachmentCard, AttachmentContent, AttachmentMedia, AttachmentTitle,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::api::{Pending, RPC_BODY_LIMIT, StreamingBehavior};
use pi_code_client::session::Session;
use pi_code_client::user_message::prompt_history;

use self::completion::Completion;
use super::context_meter::ContextMeter;
use super::model_picker::ModelPicker;
use super::panels::is_narrow;
use super::{card, show_error};
use crate::attachments::{Attachment, Content, Source, compose_prompt};
use crate::drafts::{Drafts, Replaced};
use crate::review::prs_named;
use crate::session_actions::SessionActions;
use crate::slash::{Bash, find_builtin, parse_bash, parse_slash};
use crate::store::Store;

actions!(composer, [QueueMessage]);

const CONTEXT: &str = "Composer";
const MAX_ROWS: usize = 9;
const BUTTON: Pixels = px(36.);

pub struct Composer {
    store: Entity<Store>,
    drafts: Entity<Drafts>,
    input: Entity<TextareaState>,
    /// The conversation whose draft the input shows.
    agent: Option<String>,
    completion: Completion,
    context_meter: Entity<ContextMeter>,
    model_picker: Entity<ModelPicker>,
    /// The conversation whose run is being stopped.
    stopping: Option<String>,
    /// The conversations that files are being read for, once for each time some were added.
    attaching: Vec<String>,
}

fn supports_images(session: &Session) -> bool {
    let model = session.state.as_ref().and_then(|state| state.model.as_ref());
    model.is_some_and(|model| model.input.iter().any(|kind| kind == "image"))
}

impl Composer {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let context = format!("{CONTEXT} > Input");
        cx.bind_keys([KeyBinding::new("alt-enter", QueueMessage, Some(&context))]);
        let drafts = store.read(cx).drafts.clone();
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, MAX_ROWS));
        cx.observe_in(&store, window, Self::sync).detach();
        cx.observe(&drafts, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&drafts, window, |this, _, Replaced { agent, focus, inserted }, window, cx| {
            if this.agent.as_ref() == Some(agent) {
                this.show_draft(*focus, inserted.as_deref(), window, cx);
            }
        })
        .detach();
        cx.observe(&input, |this, _, cx| this.on_input(cx)).detach();
        let mut this = Self {
            context_meter: cx.new(|cx| ContextMeter::new(store.clone(), cx)),
            model_picker: cx.new(|cx| ModelPicker::new(store.clone(), cx)),
            store,
            drafts,
            input,
            agent: None,
            completion: Completion::default(),
            stopping: None,
            attaching: Vec::new(),
        };
        this.sync(this.store.clone(), window, cx);
        this
    }

    /// Follows the store: the open conversation, and what changes its draft.
    fn sync(&mut self, _: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let agent = store.conversation.as_ref().map(|c| c.agent_id.clone());
        let editor_text = store.session().map(|session| session.live.editor_text.clone());
        let no_images =
            store.session().is_some_and(|session| session.state.is_some() && !supports_images(session));
        if self.agent != agent {
            self.agent = agent;
            self.completion = Completion::default();
            self.show_draft(true, None, window, cx);
        }
        let placeholder = match self.is_ready(cx) {
            false => "Waiting for pi…",
            true if self.is_running(cx) => "Steer or queue a message…",
            true => "Message pi…",
        };
        self.input.update(cx, |input, cx| {
            if *input.presentation().placeholder() != placeholder {
                input.set_placeholder(placeholder, window, cx);
            }
        });
        if let (Some(agent), Some(editor_text)) = (&self.agent, editor_text) {
            self.drafts.update(cx, |drafts, cx| {
                drafts.apply_editor_text(agent, editor_text.as_ref(), cx);
                let draft = drafts.get(agent);
                if no_images && draft.is_some_and(|draft| draft.attachments.iter().any(Attachment::is_image))
                {
                    drafts.retain_attachments(agent, |attachment| !attachment.is_image(), cx);
                }
            });
        }
        cx.notify();
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// The open conversation's commands.
    fn actions(&self) -> Option<SessionActions> {
        Some(SessionActions { store: self.store.clone(), agent_id: self.agent.clone()? })
    }

    /// Puts the conversation's draft in the input. If all that changed is that `inserted` took the place of
    /// the selection, that is an edit, which can be undone. `focus` focuses it unless a question or a modal
    /// dialog has the focus.
    fn show_draft(
        &mut self,
        focus: bool,
        inserted: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(agent) = &self.agent else { return };
        let draft = self.drafts.read(cx).get(agent);
        let (text, selection) = draft.map(|d| (d.text.clone(), d.selection.clone())).unwrap_or_default();
        self.input.update(cx, |input, cx| {
            // Else it would take the place of what an input method composes.
            if let Some(inserted) = inserted.filter(|_| !input.is_composing()) {
                // Without the other carets, which the draft doesn't know.
                input.set_selected_range(input.selected_range(), cx);
                input.replace(inserted.to_owned(), window, cx);
            } else {
                input.set_value(text, window, cx);
                input.set_selected_range(selection, cx);
            }
        });
        if focus && !self.store.read(cx).is_asking() && !window.has_active_dialog(cx) {
            self.focus(window, cx);
        }
        self.completion.close();
        cx.notify();
    }

    /// Keeps the references, the draft and the completions up to what the user does in the input.
    fn on_input(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        self.input.update(cx, references::mark);
        let Some(agent) = &self.agent else { return };
        let input = self.input.read(cx);
        let (text, selection) = (input.value(), input.selected_range());
        let draft = self.drafts.read(cx).get(agent);
        let shown = draft.map(|draft| (draft.text.as_str(), draft.selection.clone())).unwrap_or_default();
        if shown == (text.as_ref(), selection.clone()) {
            return;
        }
        self.drafts.update(cx, |drafts, _| drafts.edit(agent, text.to_string(), selection.clone()));
        self.complete(&text, selection, cx);
    }

    fn is_ready(&self, cx: &App) -> bool {
        self.store.read(cx).open_agent().is_some_and(|agent| agent.status == "ready")
    }

    fn is_running(&self, cx: &App) -> bool {
        self.store.read(cx).session().is_some_and(|session| session.live.run.active)
    }

    fn has_draft(&self, cx: &App) -> bool {
        let draft = self.agent.as_ref().and_then(|agent| self.drafts.read(cx).get(agent));
        draft.is_some_and(|draft| !draft.text.trim().is_empty() || !draft.attachments.is_empty())
    }

    fn is_attaching(&self) -> bool {
        self.agent.as_ref().is_some_and(|agent| self.attaching.contains(agent))
    }

    /// Whether a run is active is only known once the snapshot landed. The files being read are part
    /// of the message.
    fn can_send(&self, cx: &App) -> bool {
        let store = self.store.read(cx);
        let is_known = store.session().is_some() && !store.is_behind();
        self.is_ready(cx) && is_known && self.has_draft(cx) && !self.is_attaching()
    }

    /// Sends the draft: as a prompt, or during a run to steer it or, with `queue`, to follow it. `!`
    /// and the client's own commands run instead.
    fn send(&mut self, queue: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.agent.clone().filter(|_| self.can_send(cx)) else { return };
        let store = self.store.read(cx);
        let api = store.api.clone();
        if let Some(conversation) = &store.conversation {
            conversation.list.set_follow_mode(FollowMode::Tail);
        }
        let Some(draft) = self.drafts.read(cx).get(&agent) else { return };
        let typed = draft.text.trim().to_owned();
        if draft.attachments.is_empty() {
            if let Some(Bash { command, exclude_from_context }) = parse_bash(&typed) {
                let request = api.bash(&agent, command, exclude_from_context);
                return self.deliver(agent, request, Vec::new(), window, cx);
            }
            if let Some((name, args)) = parse_slash(&typed)
                && let Some(command) = find_builtin(name)
            {
                self.drafts.update(cx, |drafts, cx| drafts.replace(&agent, String::new(), cx));
                return self.run_builtin(command, args, window, cx);
            }
        }
        let (message, images) = compose_prompt(&typed, &draft.attachments);
        let size = message.len() + images.iter().map(|image| image.data.len()).sum::<usize>();
        if size > RPC_BODY_LIMIT {
            let [size, limit] = [size, RPC_BODY_LIMIT].map(|bytes| bytes as f64 / f64::from(1 << 20));
            let error = format!("Attachments are too large to send: {size:.1} MB of {limit} MB");
            return show_error(error, window, cx);
        }
        let streaming = self.is_running(cx).then_some(match queue {
            true => StreamingBehavior::FollowUp,
            false => StreamingBehavior::Steer,
        });
        let request = api.prompt(&agent, &message, &images, streaming);
        self.deliver(agent, request, prs_named(&typed), window, cx);
    }

    /// Empties the draft, which `request` carries, and puts it back if that fails. Else it opens the pull
    /// requests `named` in it.
    fn deliver<T: 'static>(
        &mut self,
        agent: String,
        request: Pending<T>,
        named: Vec<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.drafts.update(cx, |drafts, cx| drafts.take(&agent, cx));
        let session = self.store.read(cx).session_file(&agent).map(str::to_owned);
        cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(_) => {
                    this.drafts.update(cx, |drafts, _| drafts.delivered(&agent, id));
                    this.open_prs(agent, session, named, window, cx);
                }
                Err(error) => {
                    this.drafts.update(cx, |drafts, cx| drafts.restore(&agent, id, cx));
                    show_error(error, window, cx);
                }
            });
        })
        .detach();
    }

    /// Opens the pull requests that a message sent to `session` names. In a narrow window the pane stays
    /// closed, as it would take the place of the conversation that the user writes in.
    fn open_prs(
        &self,
        agent: String,
        session: Option<String>,
        numbers: Vec<u32>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if numbers.is_empty() {
            return;
        }
        let is_narrow = is_narrow(window);
        self.store.update(cx, |store, cx| {
            store.open_sent_prs(agent.clone(), session, numbers, cx);
            if is_narrow {
                store.review.update(cx, |review, cx| review.close_pane(&agent, cx));
            }
        });
    }

    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(actions) = self.actions().filter(|a| self.stopping.as_ref() != Some(&a.agent_id)) else {
            return;
        };
        let stopped = actions.stop_run(window, cx);
        self.stopping = Some(actions.agent_id);
        cx.spawn(async move |this, cx| {
            stopped.await;
            let _ = this.update(cx, |this, cx| {
                this.stopping = None;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The open conversation, if it takes files now, and whether these can be images.
    fn attach_target(&self, cx: &App) -> Option<(String, bool)> {
        let images = self.store.read(cx).session().map(supports_images)?;
        Some((self.agent.clone().filter(|_| self.is_ready(cx))?, images))
    }

    /// Attaches files to the open conversation's draft; each that can't be is an error.
    pub fn attach(&mut self, files: Vec<Source>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.attach_target(cx) {
            self.attach_to(target, files, window, cx);
        }
    }

    fn attach_to(
        &mut self,
        (agent, images): (String, bool),
        files: Vec<Source>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.attaching.push(agent.clone());
        cx.notify();
        let prepared = cx.background_spawn(async move {
            files.into_iter().map(|file| Attachment::prepare(file, images)).collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let (files, errors): (Vec<_>, Vec<_>) = prepared.await.into_iter().partition(Result::is_ok);
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(done) = this.attaching.iter().position(|attaching| *attaching == agent) {
                    this.attaching.swap_remove(done);
                }
                let files = files.into_iter().flatten().collect();
                this.drafts.update(cx, |drafts, cx| drafts.attach(&agent, files, cx));
                for error in errors.into_iter().filter_map(Result::err) {
                    show_error(error, window, cx);
                }
            });
        })
        .detach();
    }

    /// Asks for files. They go to this conversation, also when another one is open by then.
    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.attach_target(cx) else { return };
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let picked = cx.prompt_for_paths(options);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let files = paths.into_iter().map(Source::Path).collect();
                let _ = this.update_in(cx, |this, window, cx| {
                    this.attach_to(target, files, window, cx);
                });
            }
        })
        .detach();
    }

    /// Attaches pasted files and images. Text pastes as text; the clipboard gives an image only when
    /// it holds no text, so rich text that comes with a picture of itself does too.
    fn on_paste(&mut self, item: &ClipboardItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut files = Vec::new();
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    files.extend(paths.paths().iter().cloned().map(Source::Path));
                }
                ClipboardEntry::Image(image) => files.push(Source::Pasted(image.clone())),
                ClipboardEntry::String(_) => {}
            }
        }
        if files.is_empty() {
            return false;
        }
        self.attach(files, window, cx);
        true
    }

    fn on_enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if !action.shift {
            cx.stop_propagation();
            self.submit(false, window, cx);
        }
    }

    /// Enter: picks the highlighted completion, else sends. Files found for less than what is typed
    /// by now aren't picked.
    fn submit(&mut self, queue: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_completing(window, cx) && !self.completion.outdated {
            self.pick(self.completion.active, window, cx);
        } else {
            self.send(queue, window, cx);
        }
    }

    fn on_tab(&mut self, _: &IndentInline, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.is_completing(window, cx) {
            window.focus_next(cx);
        } else if !self.completion.outdated {
            self.pick(self.completion.active, window, cx);
        }
    }

    fn on_escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_completing(window, cx) {
            self.completion.dismissed = true;
            cx.notify();
        } else if self.is_running(cx) && !self.input.read(cx).is_composing() {
            self.stop(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// Up and Down: move in the completions, else step through the prompt history where that applies,
    /// else move the caret.
    fn on_arrow(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_completing(window, cx) {
            self.completion.step(up);
            cx.notify();
            return cx.stop_propagation();
        }
        let (Some(agent), Some(session)) = (&self.agent, self.store.read(cx).session()) else { return };
        let history = prompt_history(&session.active_branch());
        if self.drafts.update(cx, |drafts, cx| drafts.browse(agent, &history, up, cx)) {
            cx.stop_propagation();
        }
    }

    fn render_attachments(&self, attachments: &[Attachment], cx: &Context<Self>) -> impl IntoElement {
        h_flex().id("attachments").gap_2().px_3().pt_2().pb_1().overflow_x_scroll().children(
            attachments.iter().map(|attachment| {
                let key = attachment.key;
                let card = AttachmentCard::new().id(("attachment", key)).large();
                let card = match &attachment.content {
                    Content::Image { thumbnail, .. } => card
                        .axis(Axis::Vertical)
                        .media(AttachmentMedia::new().src(ImageSource::Render(thumbnail.clone()))),
                    Content::Text(_) => {
                        card.media(AttachmentMedia::new().child(Icon::new(IconName::FileText))).content(
                            AttachmentContent::new().title(AttachmentTitle::new(attachment.name.clone())),
                        )
                    }
                };
                card.tooltip(attachment.name.clone()).on_remove(cx.listener(move |this, _, _, cx| {
                    let Some(agent) = &this.agent else { return };
                    this.drafts.update(cx, |drafts, cx| {
                        drafts.retain_attachments(agent, |attachment| attachment.key != key, cx);
                    });
                }))
            }),
        )
    }

    /// The row under the text: attach on the left, what acts on the message on the right.
    fn render_controls(&self, cx: &Context<Self>) -> impl IntoElement {
        let (running, can_send) = (self.is_running(cx), self.can_send(cx));
        let round = |id: &'static str, title: &'static str| {
            Button::new(id).size(BUTTON).p_0().rounded(BUTTON / 2.).accessibility_label(title).tooltip(title)
        };
        let send = |id, title| {
            let button = round(id, title).icon(IconName::ArrowUp).disabled(!can_send);
            let button = button.loading(self.is_attaching());
            let button = if can_send { button.primary() } else { button.secondary() };
            button.on_click(cx.listener(|this, _, window, cx| this.send(false, window, cx)))
        };
        h_flex()
            .gap_2()
            .p_2()
            .child(
                round("attach", "Attach file")
                    .secondary()
                    .icon(IconName::Plus)
                    .disabled(!self.is_ready(cx))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_files(window, cx))),
            )
            // Gives up its spare room before the model's name is cut.
            .child(h_flex().flex_1().flex_shrink_0().child(self.context_meter.clone()))
            .child(div().min_w_0().child(self.model_picker.clone()))
            .when(!running, |row| row.child(send("send", "Send")))
            .when(running && !self.has_draft(cx), |row| {
                let stopping = self.stopping.is_some() && self.stopping == self.agent;
                let glyph = div().size_3().rounded_xs().bg(cx.theme().foreground);
                row.child(
                    round("stop", "Stop (Esc)")
                        .secondary()
                        .child(glyph)
                        .disabled(stopping)
                        .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx))),
                )
            })
            .when(running && self.has_draft(cx), |row| {
                row.child(
                    Button::new("queue")
                        .secondary()
                        .h(BUTTON)
                        .px_4()
                        .rounded(BUTTON / 2.)
                        .label("Queue")
                        .tooltip("Queue after this run (⌥↵)")
                        .disabled(!can_send)
                        .on_click(cx.listener(|this, _, window, cx| this.send(true, window, cx))),
                )
                .child(send("steer", "Steer — send now"))
            })
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().relative();
        let store = self.store.read(cx);
        // An agent whose pi exited takes no messages until it is restarted.
        let Some(agent) = store.open_agent().filter(|agent| agent.status != "exited") else { return root };
        let ready = agent.status == "ready";
        let draft = self.agent.as_ref().and_then(|agent| self.drafts.read(cx).get(agent));
        let attachments = draft.map(|draft| draft.attachments.as_slice()).unwrap_or_default();
        let theme = cx.theme();
        let focused = self.input.focus_handle(cx).is_focused(window);
        let composer = cx.weak_entity();
        let input = Textarea::new(&self.input)
            .appearance(false)
            .large()
            .text_size(px(15.))
            .line_height(px(24.))
            .aria_label("Message")
            .disabled(!ready)
            .token(references::render)
            .on_paste(move |item, window, cx| {
                composer.update(cx, |this, cx| this.on_paste(item, window, cx)).unwrap_or_default()
            });
        // On the input alone: the model picker in the controls has its own field and keys.
        let input = div()
            .px_1()
            .pt_1()
            .key_context(CONTEXT)
            .capture_action(cx.listener(Self::on_enter))
            .capture_action(cx.listener(|this, _: &QueueMessage, window, cx| {
                cx.stop_propagation();
                this.submit(true, window, cx);
            }))
            .capture_action(cx.listener(Self::on_tab))
            .capture_action(cx.listener(|_, _: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            }))
            .capture_action(cx.listener(Self::on_escape))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| this.on_arrow(true, window, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| this.on_arrow(false, window, cx)))
            .child(input);
        root.when(self.is_completing(window, cx), |root| root.child(self.render_completions(cx))).child(
            card(cx)
                .when(focused, |card| card.border_color(theme.ring))
                .when(!attachments.is_empty(), |card| card.child(self.render_attachments(attachments, cx)))
                .child(input)
                .child(self.render_controls(cx)),
        )
    }
}
