//! Showing more of a file than its patch has: the buttons in the strips between its hunks, and the file's
//! text, which is read at the first click on one and kept for as long as the patch stays.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::*;
use pi_code_client::api::{Api, Revalidated};

use super::context::{self, Direction, Expanded, Gap, STEP, Shown};
use super::{FileKey, FileStack};
use crate::views::look::Look;
use crate::views::show_error;
use crate::visible::{visible, visible_message};

/// The file on disk isn't the one that the diff shown is of: it changed since, so the diff is to be read
/// again.
pub struct Outdated;

impl EventEmitter<Outdated> for FileStack {}

/// What is shown of a file around the hunks of its patch.
#[derive(Default)]
pub struct Around {
    pub gaps: Vec<Gap>,
    shown: Shown,
    /// The whole file after the change, once it was read.
    text: Option<Arc<str>>,
    /// Reads it, and arranges its lines.
    task: Option<Task<()>>,
    /// The diff was asked for again as the file didn't fit it.
    is_reported: bool,
}

impl Around {
    pub fn new(gaps: Vec<Gap>) -> Self {
        Self { gaps, ..Default::default() }
    }
}

/// The text of a file, or why there is none.
async fn read(api: Api, agent: String, path: String, rev: Option<String>) -> Result<Arc<str>, String> {
    match api.file_content(&agent, &path, rev.as_deref(), None).await {
        Ok(Revalidated::Changed { value, .. }) => {
            let why = if value.binary { "it is a binary file" } else { "it is over 1 MB" };
            value.content.ok_or_else(|| why.into())
        }
        Ok(Revalidated::Unchanged) => Err("the server didn't send it".into()),
        Err(error) => Err(error.to_string()),
    }
}

impl FileStack {
    /// The buttons at the start of a strip that stands for unchanged lines.
    pub(super) fn strip_buttons(this: &Entity<Self>, key: &FileKey, strip: usize, cx: &App) -> Option<Div> {
        let stack = this.read(cx);
        let file = stack.files.get(key)?;
        let gap = file.around.gaps.iter().find(|gap| gap.strip == strip)?;
        let hidden = file.lines.as_ref()?.diff_marks()?.strips[strip].hidden;
        let muted = Look::of(cx).muted;
        let button = |direction: &Direction| {
            let (id, icon, label) = match direction {
                Direction::Down => {
                    ("show-below", IconName::ArrowDownFromLine, format!("Show {STEP} more lines below"))
                }
                Direction::Up => {
                    ("show-above", IconName::ArrowUpFromLine, format!("Show {STEP} more lines above"))
                }
                Direction::All if hidden == 1 => {
                    ("show-all", IconName::UnfoldVertical, "Show the unchanged line".into())
                }
                Direction::All => {
                    ("show-all", IconName::UnfoldVertical, format!("Show the {hidden} unchanged lines"))
                }
            };
            let (this, key, gap, direction) = (this.downgrade(), key.clone(), gap.ix, *direction);
            Button::new((id, strip))
                .ghost()
                .xsmall()
                .icon(icon)
                .text_color(muted)
                .accessibility_label(label.clone())
                .tooltip(label)
                .on_click(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.show_more(&key, gap, direction, window, cx));
                })
        };
        Some(h_flex().gap_0p5().children(gap.directions.iter().map(button)))
    }

    /// Shows more lines of a gap. One click at a time: the next one goes on from what this one shows.
    fn show_more(
        &mut self,
        key: &FileKey,
        gap: usize,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The tab is of the open conversation, as the references from it are.
        let store = self.store.read(cx);
        let Some(agent) = store.conversation.as_ref().map(|open| open.agent_id.clone()) else { return };
        let (api, rev) = (store.api.clone(), self.revs.new.clone());
        let Some(file) = self.files.get_mut(key).filter(|file| file.around.task.is_none()) else { return };
        let Some(patch) = file.diff.patch.clone() else { return };
        let (path, known) = (file.diff.path.clone(), file.around.text.clone());
        let mut shown = file.around.shown.clone();
        shown.add(gap, direction);
        let key = key.clone();
        file.around.task = Some(cx.spawn_in(window, async move |this, cx| {
            let text = match known {
                Some(text) => Ok(text),
                None => read(api, agent, path, rev).await,
            };
            let made = match text {
                Ok(text) => {
                    let arranged = cx.background_executor().spawn(async move {
                        let expanded = context::expand(&patch, &text, &shown);
                        expanded.map(|expanded| (expanded, text, shown))
                    });
                    Ok(arranged.await)
                }
                Err(error) => Err(error),
            };
            let _ = this.update_in(cx, |this, window, cx| this.take_in_more(&key, made, window, cx));
        }));
    }

    /// `made` is None when the text doesn't fit the patch.
    fn take_in_more(
        &mut self,
        key: &FileKey,
        made: Result<Option<(Expanded, Arc<str>, Shown)>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_on_disk = self.revs.new.is_none();
        let Some(file) = self.files.get_mut(key) else { return };
        file.around.task = None;
        let path = &file.diff.path;
        match made {
            Ok(Some((Expanded { diff, gaps }, text, shown))) => {
                let lines = Rc::new(diff.lines(path));
                file.around = Around { gaps, shown, text: Some(text), ..Default::default() };
                self.set_lines(key, lines, window, cx);
            }
            // Asked for once: git can compare something else than what the file has, as a filter makes of it.
            Ok(None) if is_on_disk && !file.around.is_reported => {
                file.around.is_reported = true;
                cx.emit(Outdated);
            }
            Ok(None) => {
                show_error(visible(format!("The diff of {path} doesn't fit the file.")), window, cx);
            }
            Err(error) => {
                show_error(visible_message(format!("Couldn't show more of {path}: {error}")), window, cx);
            }
        }
    }
}
