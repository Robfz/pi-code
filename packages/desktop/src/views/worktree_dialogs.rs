//! The dialogs that make a worktree and remove one.

use std::cell::Cell;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogFooter, DialogId};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, WindowExt as _, v_flex};
use gpui_kit::*;

use pi_code_client::overview::base_name;

use super::confirmation::{Question, ask, name_in_title};
use super::{error_text, show_error};
use crate::store::Store;
use crate::visible::{visible, visible_lines};

// ---------------------------------------------------------------------------
// New worktree

/// Asks for the name and branch of a new worktree in the repository `repo` (`Group::path`), called `label`, makes
/// it and shows the conversation that starts there.
pub fn open_new(repo: String, label: SharedString, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    open_new_over(None, repo, label, store, window, cx);
}

/// As `open_new`, over the dialog that it is asked for in, which closes with it once the worktree is made.
pub fn open_new_over(
    below: Option<DialogId>,
    repo: String,
    label: SharedString,
    store: &Entity<Store>,
    window: &mut Window,
    cx: &mut App,
) {
    let title = SharedString::from(format!("New worktree in {}", name_in_title(&label)));
    let form = cx.new(|cx| NewWorktree::new(repo, store.clone(), window, cx));
    let takes_focus = Cell::new(true);
    let id = window.open_dialog(cx, {
        let form = form.clone();
        move |dialog, window, cx| {
            if takes_focus.replace(false) {
                form.read(cx).name.focus_handle(cx).focus(window, cx);
            }
            let (submitted, cancelled) = (form.clone(), form.clone());
            dialog
                .title(title.clone())
                .child(form.clone())
                .on_ok(move |_, window, cx| {
                    submitted.update(cx, |form, cx| form.submit(window, cx));
                    false
                })
                .on_cancel(move |_, _, cx| !cancelled.read(cx).busy)
        }
    });
    form.update(cx, |form, _| form.dialogs = [Some(id), below]);
}

/// What is wrong with the name of a worktree's folder, which the server would refuse.
fn name_problem(name: &str) -> Option<&'static str> {
    if name.contains('/') {
        Some("The name is a single folder: no “/”.")
    } else if name.starts_with('.') {
        Some("The name can't start with “.”.")
    } else {
        None
    }
}

struct NewWorktree {
    store: Entity<Store>,
    repo: String,
    name: Entity<InputState>,
    branch: Entity<InputState>,
    /// Why the server didn't make it as it is written.
    error: Option<SharedString>,
    /// It is being made. The dialog stays until then.
    busy: bool,
    /// What closes once it is made: its own dialog, and the one below.
    dialogs: [Option<DialogId>; 2],
}

impl NewWorktree {
    fn new(repo: String, store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("my-feature"));
        let branch = cx.new(|cx| InputState::new(window, cx).placeholder("Same as the name"));
        for input in [&name, &branch] {
            cx.subscribe_in(input, window, |this, _, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.edited(window, cx);
                }
            })
            .detach();
        }
        Self { store, repo, name, branch, error: None, busy: false, dialogs: [None; 2] }
    }

    fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let name = self.name.read(cx).value().trim().to_owned();
        let placeholder = if name.is_empty() { "Same as the name".to_owned() } else { name };
        self.branch.update(cx, |branch, cx| branch.set_placeholder(placeholder, window, cx));
        cx.notify();
    }

    /// The name and the branch, unless the name can't be one.
    fn written(&self, cx: &App) -> Option<(String, Option<String>)> {
        let [name, branch] = [&self.name, &self.branch].map(|input| input.read(cx).value().trim().to_owned());
        let is_name = !name.is_empty() && name_problem(&name).is_none();
        is_name.then(|| (name, Some(branch).filter(|branch| !branch.is_empty())))
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, branch)) = self.written(cx).filter(|_| !self.busy) else { return };
        // Its folder can still be there, and what is said of the one that goes would be of this one.
        if self.store.read(cx).removing().is_some_and(|path| base_name(path) == name) {
            self.error = Some("A worktree with this name is being removed.".into());
            return cx.notify();
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let made = self
            .store
            .update(cx, |store, cx| store.create_worktree(&self.repo, &name, branch.as_deref(), cx));
        cx.spawn_in(window, async move |this, cx| {
            let result = made.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        for id in this.dialogs.into_iter().flatten() {
                            window.close_dialog_by_id(id, cx);
                        }
                    }
                    Err(error) => this.error = Some(visible_lines(&error.to_string())),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for NewWorktree {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, mono) = (theme.muted_foreground, theme.mono_font_family.clone());
        let about = "Fetches origin, creates the folder with the repo's other worktrees (beside main, or in the \
                     <repo>.worktrees folder beside the checkout) on a new branch from origin/main, or \
                     origin/master when origin has no main, and opens a conversation there.";
        let field = |label: &'static str, input: &Entity<InputState>| {
            v_flex()
                .gap_1()
                .child(div().text_xs().font_weight(FontWeight::MEDIUM).text_color(muted).child(label))
                .child(Input::new(input).id(label).aria_label(label).font_family(mono.clone()))
        };
        let problem = name_problem(self.name.read(cx).value().trim());
        let label = if self.busy { "Fetching…" } else { "Create worktree" };
        let create = Button::new("create")
            .primary()
            // A mark that turns would draw the window for as long as git fetches.
            .icon(if self.busy { IconName::LoaderCircle } else { IconName::GitBranchPlus })
            .label(label)
            .disabled(self.busy || self.written(cx).is_none())
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let cancel = Button::new("cancel").label("Cancel").disabled(self.busy).on_click(cx.listener(
            |this, _, window, cx| {
                if let Some(id) = this.dialogs[0] {
                    window.close_dialog_by_id(id, cx);
                }
            },
        ));
        v_flex()
            .gap_4()
            .child(div().text_sm().text_color(muted).child(about))
            .child(
                field("Name", &self.name)
                    .children(problem.map(|problem| error_text(problem.into(), cx).text_sm())),
            )
            .child(field("Branch", &self.branch))
            .children(self.error.clone().map(|error| error_text(error, cx).text_sm()))
            .child(DialogFooter::new().child(cancel).child(create))
    }
}

// ---------------------------------------------------------------------------
// Remove worktree

/// Asks whether to remove the worktree at `path`, called `label`, and has `Store::remove_worktree` do it. Asks
/// again when changes would be lost. Nothing happens while another is being removed, so that a second question
/// is always about the one that was asked about last.
pub fn confirm_remove(
    path: String,
    label: SharedString,
    store: &Entity<Store>,
    window: &mut Window,
    cx: &mut App,
) {
    if store.read(cx).removing().is_none() {
        ask_to_remove(path, label, false, store.clone(), window, cx);
    }
}

/// `is_dirty` when the server refused to remove it, as changes would be lost. Only then it is removed by force.
fn ask_to_remove(
    path: String,
    label: SharedString,
    is_dirty: bool,
    store: Entity<Store>,
    window: &mut Window,
    cx: &mut App,
) {
    let (name, folder) = (name_in_title(&label), visible(path.clone()));
    let question = if is_dirty {
        Question {
            title: format!("Remove {name} anyway?").into(),
            text: vec![
                format!("{name} has uncommitted changes or submodules. Changes will be lost.").into(),
                folder,
            ],
            confirm: "Remove anyway",
        }
    } else {
        Question {
            title: format!("Remove {name}?").into(),
            text: vec![
                format!(
                    "Deletes {folder} and its conversations (moved to the Trash) and stops the live ones; the \
                     branch is kept."
                )
                .into(),
            ],
            confirm: "Remove",
        }
    };
    ask(question, window, cx, move |window, cx| {
        let Some(removed) = store.update(cx, |store, cx| store.remove_worktree(&path, is_dirty, cx)) else {
            let note = Notification::info("Another worktree is being removed");
            return window.push_notification(note, cx);
        };
        window
            .spawn(cx, async move |cx| {
                let result = removed.await;
                let _ = cx.update(|window, cx| match result {
                    Ok(()) => {
                        let note = format!("Removed {}", name_in_title(&label));
                        window.push_notification(Notification::success(note), cx);
                    }
                    Err(error) if !is_dirty && error.code() == Some("worktree_dirty") => {
                        ask_to_remove(path, label, true, store, window, cx);
                    }
                    Err(error) => show_error(error, window, cx),
                });
            })
            .detach();
    });
}
