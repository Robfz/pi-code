//! The search for a file, by parts of its path. What was found stays until the next answer.

use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::{ActiveTheme as _, Icon, IndexPath, h_flex};
use gpui_kit::*;
use pi_code_client::paths::split_path;

use super::message;
use crate::store::Store;
use crate::views::error_text;
use crate::views::look::{Look, META, MICRO, STEP};
use crate::views::panels::is_narrow;
use crate::visible::visible;

const DEBOUNCE: Duration = Duration::from_millis(250);

pub struct Search {
    store: Entity<Store>,
    agent: String,
    command: Entity<CommandState>,
    /// The files last found, best first, or why there are none. None before the first answer.
    found: Option<Result<Vec<String>, SharedString>>,
    /// Waits for the typing to pause, then for the answer.
    task: Option<Task<()>>,
    is_asking: bool,
}

impl Search {
    pub fn new(store: Entity<Store>, agent: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = store.read(cx).review.read(cx).of(&agent).files.query.clone();
        let command = cx.new(|cx| {
            let mut command = CommandState::new(window, cx);
            command.set_query(query, window, cx);
            command
        });
        Self { store, agent, command, found: None, task: None, is_asking: false }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.command.focus_handle(cx).focus(window, cx);
    }

    pub fn is_busy(&self) -> bool {
        self.is_asking
    }

    /// Searches for what is typed, unless that was answered.
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.task.is_none() && !matches!(self.found, Some(Ok(_))) {
            self.refresh(window, cx);
        }
    }

    /// Searches again: files come and go.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search(Duration::ZERO, window, cx);
    }

    fn query(&self, cx: &App) -> String {
        self.command.read(cx).query(cx).trim().to_owned()
    }

    /// Asks for the files that what is typed stands for, after a pause. What was asked before is dropped.
    fn search(&mut self, pause: Duration, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        (self.task, self.is_asking) = (None, false);
        let query = self.query(cx);
        if query.is_empty() {
            self.found = None;
            return;
        }
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let request = this.update(cx, |this, cx| {
                this.is_asking = true;
                cx.notify();
                this.store.read(cx).api.search_files(&this.agent, &query)
            });
            let Ok(request) = request else { return };
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                // It can quote a path.
                let failure = |error| visible(format!("Couldn't search the files: {error}"));
                this.found = Some(result.map_err(failure));
                (this.task, this.is_asking) = (None, false);
                cx.notify();
            });
        }));
    }

    fn on_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let review = self.store.read(cx).review.clone();
        let is_same = review.read(cx).of(&self.agent).files.query.trim() == query.trim();
        review.update(cx, |review, cx| review.set_query(&self.agent, query.to_owned(), cx));
        if !is_same {
            self.search(DEBOUNCE, window, cx);
        }
    }

    fn pick(&mut self, ix: IndexPath, window: &Window, cx: &mut Context<Self>) {
        // Enter is for what is typed, and these were found for something else. A click is for what is seen.
        if self.task.is_some() && window.last_input_was_keyboard() {
            return;
        }
        let Some(Ok(files)) = &self.found else { return };
        let Some(path) = files.get(ix.row).cloned() else { return };
        let review = self.store.read(cx).review.clone();
        review.update(cx, |review, cx| review.open_file(&self.agent, path, None, None, cx));
    }

    /// Gives the focus back to the composer, which in a narrow window the pane is in the place of.
    fn leave(&self, window: &mut Window, cx: &mut App) {
        if is_narrow(window) {
            let review = self.store.read(cx).review.clone();
            review.update(cx, |review, cx| review.close_pane(&self.agent, cx));
        } else {
            // The dock gives it to the composer, or to the question in its place.
            window.blur(cx);
        }
    }

    /// What is under the field while no files are.
    fn note(&self, cx: &App) -> Option<Note> {
        match &self.found {
            _ if self.query(cx).is_empty() => Some(Note::Message("Type to search files")),
            Some(Err(error)) => Some(Note::Error(error.clone())),
            Some(Ok(_)) => Some(Note::Message("No matching files")),
            None => None,
        }
    }
}

enum Note {
    Message(&'static str),
    Error(SharedString),
}

impl Note {
    fn render(&self, cx: &App) -> AnyElement {
        match self {
            Self::Message(text) => message((*text).into(), cx),
            Self::Error(error) => {
                error_text(error.clone(), cx).w_full().p_3().text_size(META).into_any_element()
            }
        }
    }
}

/// A file: its name, then the folder it is in, which gives way first.
fn item(path: &str) -> CommandItem {
    let (name, folder) = split_path(path);
    let (name, folder) = (visible(name.to_owned()), visible(folder.to_owned()));
    CommandItem::new().label(visible(path.to_owned())).child(move |_, cx| {
        let look = Look::of(cx);
        h_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .text_size(STEP)
            .child(Icon::new(IconName::File).size(px(16.)).flex_none().text_color(look.muted))
            .child(div().flex_none().max_w(relative(0.8)).truncate().child(name.clone()))
            .child(div().min_w_0().truncate().text_size(MICRO).text_color(look.muted).child(folder.clone()))
    })
}

impl Render for Search {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let [typed, picked, left] = [this.clone(), this.clone(), this];
        let files = self.found.iter().flatten().flatten();
        let note = self.note(cx);
        Command::new(&self.command)
            .filterable(false)
            .bordered(false)
            .bg(cx.theme().background)
            .size_full()
            .max_h(relative(1.))
            .placeholder("Search files")
            .aria_label("Search files")
            .items(files.map(|path| item(path)))
            .empty(move |_, _, cx| div().children(note.as_ref().map(|note| note.render(cx))))
            .on_query(move |query, window, cx| {
                let _ = typed.update(cx, |this, cx| this.on_query(query, window, cx));
            })
            .on_confirm(move |ix, window, cx| {
                let _ = picked.update(cx, |this, cx| this.pick(ix, window, cx));
            })
            .on_cancel(move |window, cx| {
                let _ = left.update(cx, |this, cx| this.leave(window, cx));
            })
    }
}
