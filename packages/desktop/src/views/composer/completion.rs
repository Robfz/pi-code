//! The menu over the composer: slash commands while the text is a lone `/word`, files while the
//! caret is in an `@path`.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::component::list::ListItem;
use gpui_kit::component::{ActiveTheme as _, ThemeStyled as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::protocol::SlashCommand;

use super::Composer;
use crate::slash::{Mention, Suggestion, mention, mention_text, slash_query, suggest};

/// How long pi's commands are kept before they are asked for again.
const COMMANDS_FRESH: Duration = Duration::from_secs(60);
const SEARCH_DELAY: Duration = Duration::from_millis(100);

#[derive(PartialEq)]
enum Trigger {
    Command(String),
    File(Mention),
}

enum Item {
    Command(Suggestion),
    File(String),
}

struct Commands {
    asked_at: std::time::Instant,
    list: Vec<SlashCommand>,
}

/// The completions of the open conversation's text.
#[derive(Default)]
pub(super) struct Completion {
    trigger: Option<Trigger>,
    items: Vec<Item>,
    pub(super) active: usize,
    /// Closed with Escape, until something else is completed.
    pub(super) dismissed: bool,
    /// The files are the previous query's: this one's haven't arrived.
    pub(super) outdated: bool,
    commands: Option<Commands>,
    /// The file search of the current trigger.
    search: Option<Task<()>>,
    scroll: ScrollHandle,
}

impl Completion {
    /// Moves the highlight by one, around the ends.
    pub(super) fn step(&mut self, up: bool) {
        let count = self.items.len();
        self.active = (self.active + if up { count - 1 } else { 1 }) % count;
        self.scroll.scroll_to_item(self.active);
    }

    /// Completes nothing until the next edit.
    pub(super) fn close(&mut self) {
        self.trigger = None;
        self.search = None;
        self.dismissed = false;
        self.items.clear();
    }

    fn set_items(&mut self, items: Vec<Item>) {
        self.items = items;
        self.active = 0;
        self.outdated = false;
        self.scroll.scroll_to_item(0);
    }

    /// Moves the highlight to the command `name`, if it is there.
    fn highlight(&mut self, name: Option<&str>) {
        let is_it =
            |item: &Item| matches!(item, Item::Command(command) if Some(command.name.as_str()) == name);
        if let Some(index) = self.items.iter().position(is_it) {
            self.active = index;
            self.scroll.scroll_to_item(index);
        }
    }

    /// The command highlighted.
    fn active_command(&self) -> Option<&str> {
        match self.items.get(self.active)? {
            Item::Command(command) => Some(&command.name),
            Item::File(_) => None,
        }
    }
}

impl Composer {
    pub(super) fn is_completing(&self, window: &Window, cx: &App) -> bool {
        let Completion { items, dismissed, .. } = &self.completion;
        !items.is_empty() && !dismissed && self.is_ready(cx) && self.input.focus_handle(cx).is_focused(window)
    }

    /// Finds what to complete in the text.
    pub(super) fn complete(&mut self, text: &str, selection: Range<usize>, cx: &mut Context<Self>) {
        let trigger = match slash_query(text) {
            Some(query) => Some(Trigger::Command(query.to_owned())),
            None if selection.is_empty() => mention(text, selection.end).map(Trigger::File),
            None => None,
        };
        if self.completion.trigger == trigger {
            return;
        }
        let continues = match (&self.completion.trigger, &trigger) {
            (Some(Trigger::Command(_)), Some(Trigger::Command(_))) => true,
            (Some(Trigger::File(old)), Some(Trigger::File(new))) => old.range.start == new.range.start,
            _ => false,
        };
        if !continues {
            self.completion.set_items(Vec::new());
            self.completion.dismissed = false;
        }
        self.completion.search = None;
        match &trigger {
            None => {}
            Some(Trigger::Command(query)) => {
                self.fetch_commands(cx);
                self.suggest_commands(query);
            }
            Some(Trigger::File(mention)) if mention.query.is_empty() => {
                self.completion.set_items(Vec::new());
            }
            // The files of the previous query stay until this one's arrive.
            Some(Trigger::File(mention)) => {
                self.completion.search = Some(self.search_files(mention.query.clone(), cx));
                self.completion.outdated = true;
            }
        }
        self.completion.trigger = trigger;
    }

    fn suggest_commands(&mut self, query: &str) {
        let commands = self.completion.commands.as_ref().map(|c| c.list.as_slice()).unwrap_or_default();
        let items = suggest(commands, query).into_iter().map(Item::Command).collect();
        self.completion.set_items(items);
    }

    /// Asks pi for its commands, unless it just was.
    fn fetch_commands(&mut self, cx: &mut Context<Self>) {
        let Some(agent) = self.agent.clone().filter(|_| self.is_ready(cx)) else { return };
        let now = cx.background_executor().now();
        if self.completion.commands.as_ref().is_some_and(|c| now - c.asked_at < COMMANDS_FRESH) {
            return;
        }
        let list = self.completion.commands.take().map(|c| c.list).unwrap_or_default();
        self.completion.commands = Some(Commands { asked_at: now, list });
        let request = self.store.read(cx).api.commands(&agent);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                if this.agent.as_ref() != Some(&agent) {
                    return;
                }
                // A failure asks again at the next keystroke.
                this.completion.commands = result.ok().map(|list| Commands { asked_at: now, list });
                if let Some(Trigger::Command(query)) = &this.completion.trigger {
                    let query = query.clone();
                    let highlighted = this.completion.active_command().map(str::to_owned);
                    this.suggest_commands(&query);
                    this.completion.highlight(highlighted.as_deref());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn search_files(&self, query: String, cx: &mut Context<Self>) -> Task<()> {
        let request = self.agent.clone().map(|agent| (self.store.read(cx).api.clone(), agent));
        cx.spawn(async move |this, cx| {
            let Some((api, agent)) = request else { return };
            cx.background_executor().timer(SEARCH_DELAY).await;
            // Without an answer there is nothing to complete.
            let mut files = api.search_files(&agent, &query).await.unwrap_or_default();
            // A path typed in full leaves Enter to send.
            if files.first() == Some(&query) {
                files.clear();
            }
            let _ = this.update(cx, |this, cx| {
                this.completion.set_items(files.into_iter().map(Item::File).collect());
                cx.notify();
            });
        })
    }

    /// Accepts the item at `index`: completes the text, or runs a command that takes no argument.
    pub(super) fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (range, text) = match (self.completion.items.get(index), &self.completion.trigger) {
            (Some(Item::Command(command)), _) => {
                if let Some(builtin) = command.builtin.filter(|command| command.argument_hint.is_none()) {
                    if let Some(agent) = &self.agent {
                        self.drafts.update(cx, |drafts, cx| drafts.replace(agent, String::new(), cx));
                    }
                    return self.run_builtin(builtin, "", window, cx);
                }
                (0..self.input.read(cx).text().len(), format!("/{} ", command.name))
            }
            (Some(Item::File(path)), Some(Trigger::File(mention))) => {
                (mention.range.clone(), mention_text(path))
            }
            _ => return,
        };
        self.input.update(cx, |input, cx| {
            input.set_selected_range(range, cx);
            input.replace(text, window, cx);
        });
    }

    pub(super) fn render_completions(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, mono) = (theme.muted_foreground, theme.mono_font_family.clone());
        let row = |(index, item): (usize, &Item)| {
            let label = match item {
                Item::Command(command) => format!("/{}", command.name),
                Item::File(path) => path.clone(),
            };
            let content = match item {
                Item::Command(command) => h_flex()
                    .w_full()
                    .gap_2()
                    .child(div().flex_none().font_family(mono.clone()).child(format!("/{}", command.name)))
                    .children(command.builtin.and_then(|builtin| builtin.argument_hint).map(|hint| {
                        div().flex_none().font_family(mono.clone()).text_xs().text_color(muted).child(hint)
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(muted)
                            .child(command.description.clone()),
                    )
                    .child(div().flex_none().text_xs().text_color(muted).child(command.source)),
                Item::File(path) => {
                    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
                    h_flex().w_full().gap_2().child(div().flex_none().child(name.to_owned())).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(muted)
                            .child(folder.to_owned()),
                    )
                }
            };
            ListItem::new(("completion", index))
                .accessibility_label(label)
                .text_sm()
                .rounded(cx.theme().radius)
                .selected(index == self.completion.active)
                .on_mouse_enter(cx.listener(move |this, _, _, cx| {
                    if this.completion.active != index {
                        this.completion.active = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
                .child(content)
        };
        let list = v_flex()
            .id("completions")
            .max_h(px(256.))
            .p_1()
            .overflow_y_scroll()
            .track_scroll(&self.completion.scroll)
            .children(self.completion.items.iter().enumerate().map(row));
        deferred(
            div().absolute().left_0().right_0().bottom(relative(1.)).pb_2().child(
                div()
                    .occlude()
                    .popover_style(cx)
                    // The input keeps the focus.
                    .capture_any_mouse_down(|_, window, _| window.prevent_default())
                    .child(list),
            ),
        )
    }
}
