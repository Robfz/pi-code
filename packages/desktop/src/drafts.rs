//! Composer drafts, one per conversation: a port of `packages/web/src/store/drafts.ts`. Text and
//! selection are written to a file on every change, so they survive a restart; attachments last as
//! long as the app.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::PathBuf;

use gpui_kit::{App, Context, EventEmitter, Global};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use pi_code_client::live::EditorText;
use serde::{Deserialize, Serialize};

use crate::attachments::Attachment;

/// The folder the app keeps its files in. While it isn't set, as in tests, nothing is written.
pub struct DataDir(pub PathBuf);

impl Global for DataDir {}

#[derive(Clone, Default)]
pub struct Draft {
    pub text: String,
    /// In bytes of `text`.
    pub selection: Range<usize>,
    pub attachments: Vec<Attachment>,
    /// While browsing prompt history, the entry shown (0 is the newest).
    pub history_index: Option<usize>,
    /// The last `set_editor_text` request seen, 0 when there was none yet.
    editor_text_seen: Option<u64>,
}

/// What is written of a draft.
#[derive(Deserialize, Serialize)]
struct Stored {
    text: String,
    selection: Range<usize>,
}

/// The conversation's text was changed by something else than typing in the composer.
pub struct Replaced(pub String);

pub struct Drafts {
    drafts: HashMap<String, Draft>,
    file: Option<PathBuf>,
}

impl EventEmitter<Replaced> for Drafts {}

fn caret_at(offset: usize) -> Range<usize> {
    offset..offset
}

impl Drafts {
    /// The drafts of the conversations on the server at `origin`.
    pub fn new(origin: &str, cx: &App) -> Self {
        let name = format!("{}.json", utf8_percent_encode(origin, NON_ALPHANUMERIC));
        let file = cx.try_global::<DataDir>().map(|dir| dir.0.join("drafts").join(name));
        Self { drafts: file.as_ref().map(read).unwrap_or_default(), file }
    }

    pub fn get(&self, agent: &str) -> Option<&Draft> {
        self.drafts.get(agent)
    }

    fn draft(&mut self, agent: &str) -> &mut Draft {
        self.drafts.entry(agent.to_owned()).or_default()
    }

    /// Typing and caret moves.
    pub fn edit(&mut self, agent: &str, text: String, selection: Range<usize>) {
        let draft = self.draft(agent);
        draft.text = text;
        draft.selection = selection;
        self.save();
    }

    pub fn attach(&mut self, agent: &str, files: Vec<Attachment>, cx: &mut Context<Self>) {
        self.draft(agent).attachments.extend(files);
        cx.notify();
    }

    pub fn retain_attachments(
        &mut self,
        agent: &str,
        keep: impl Fn(&Attachment) -> bool,
        cx: &mut Context<Self>,
    ) {
        self.draft(agent).attachments.retain(keep);
        cx.notify();
    }

    fn set(&mut self, agent: &str, text: String, selection: Range<usize>, cx: &mut Context<Self>) {
        self.edit(agent, text, selection);
        cx.emit(Replaced(agent.to_owned()));
        cx.notify();
    }

    /// Replaces the text; the caret goes to its end.
    pub fn replace(&mut self, agent: &str, text: String, cx: &mut Context<Self>) {
        self.draft(agent).history_index = None;
        let caret = caret_at(text.len());
        self.set(agent, text, caret, cx);
    }

    /// Steps through `history`, newest first, older from the start of the text or newer from its end.
    /// Starts only from an empty text, so a draft is never replaced; past the newest entry the text
    /// is empty again. Returns whether there was a step to take.
    pub fn browse(&mut self, agent: &str, history: &[String], older: bool, cx: &mut Context<Self>) -> bool {
        let draft = self.draft(agent);
        let shown = draft.history_index;
        if draft.selection != caret_at(if older { 0 } else { draft.text.len() }) {
            return false;
        }
        let index = match (shown, older) {
            (None, true) if draft.text.is_empty() => Some(0),
            (None, _) => return false,
            (Some(shown), true) => Some(shown + 1),
            (Some(shown), false) => shown.checked_sub(1),
        };
        let entry = index.and_then(|index| history.get(index));
        if older && entry.is_none() {
            return shown.is_some();
        }
        draft.history_index = index.filter(|_| entry.is_some());
        let text = entry.cloned().unwrap_or_default();
        let caret = caret_at(if older { 0 } else { text.len() });
        self.set(agent, text, caret, cx);
        true
    }

    /// Empties the draft to send it.
    pub fn take(&mut self, agent: &str, cx: &mut Context<Self>) -> Draft {
        let draft = self.draft(agent);
        let seen = draft.editor_text_seen;
        let taken = std::mem::replace(draft, Draft { editor_text_seen: seen, ..Draft::default() });
        self.set(agent, String::new(), 0..0, cx);
        taken
    }

    /// Puts back what a failed send took, except where the draft was written to since.
    pub fn restore(&mut self, agent: &str, taken: Draft, cx: &mut Context<Self>) {
        let draft = self.draft(agent);
        if draft.attachments.is_empty() {
            draft.attachments = taken.attachments;
        }
        if draft.text.is_empty() {
            self.replace(agent, taken.text, cx);
        }
        cx.notify();
    }

    /// Applies an extension's `set_editor_text` once. The first call only takes note of the request
    /// already there: it was made before the conversation was opened here.
    pub fn apply_editor_text(&mut self, agent: &str, request: Option<&EditorText>, cx: &mut Context<Self>) {
        let nonce = request.map_or(0, |request| request.nonce);
        let seen = self.draft(agent).editor_text_seen.replace(nonce);
        if let Some(request) = request.filter(|_| seen.is_some_and(|seen| seen != nonce)) {
            self.replace(agent, request.text.clone(), cx);
        }
    }

    /// Drops the drafts of the conversations `keep` rejects.
    pub fn prune(&mut self, keep: impl Fn(&str) -> bool) {
        let before = self.drafts.len();
        self.drafts.retain(|agent, _| keep(agent));
        if self.drafts.len() < before {
            self.save();
        }
    }

    /// A failure is only logged: the drafts stay in memory, and the next change writes them again.
    fn save(&self) {
        if let Some(file) = &self.file
            && let Err(error) = write(file, &self.drafts)
        {
            eprintln!("drafts: {error}");
        }
    }
}

fn read(file: &PathBuf) -> HashMap<String, Draft> {
    let stored = fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let stored: HashMap<String, Stored> = stored.unwrap_or_default();
    let restore = |Stored { text, selection }: Stored| {
        let valid = text.get(selection.clone()).is_some();
        let selection = if valid { selection } else { caret_at(text.len()) };
        Draft { text, selection, ..Draft::default() }
    };
    stored.into_iter().map(|(agent, draft)| (agent, restore(draft))).collect()
}

fn write(file: &PathBuf, drafts: &HashMap<String, Draft>) -> io::Result<()> {
    let stored: HashMap<&str, Stored> = drafts
        .iter()
        .filter(|(_, draft)| !draft.text.is_empty())
        .map(|(agent, Draft { text, selection, .. })| {
            (agent.as_str(), Stored { text: text.clone(), selection: selection.clone() })
        })
        .collect();
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // Renamed into place, so a crash can't leave half a file.
    let partial = file.with_extension("tmp");
    fs::write(&partial, serde_json::to_vec(&stored)?)?;
    fs::rename(partial, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachments::Content;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    fn drafts(cx: &mut TestAppContext) -> Entity<Drafts> {
        cx.new(|cx| Drafts::new("http://localhost:1", cx))
    }

    /// A folder removed at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("pi-code-drafts-{}-{name}", std::process::id()));
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn shown(drafts: &Drafts, agent: &str) -> (String, Range<usize>) {
        drafts.get(agent).map(|d| (d.text.clone(), d.selection.clone())).unwrap_or_default()
    }

    fn file(name: &str) -> Attachment {
        Attachment { key: 0, name: name.to_owned().into(), content: Content::Text("x".into()) }
    }

    #[gpui::test]
    fn drafts_are_kept_per_conversation_and_across_restarts(cx: &mut TestAppContext) {
        let folder = Folder::new("restart");
        cx.update(|cx| cx.set_global(DataDir(folder.0.clone())));
        let first = drafts(cx);
        first.update(cx, |drafts, cx| {
            drafts.edit("a", "héllo".into(), 1..3);
            drafts.edit("b", "two".into(), 0..0);
            drafts.edit("c", "sent".into(), 4..4);
            drafts.take("c", cx);
            drafts.attach("a", vec![file("a.txt")], cx);
        });
        let second = drafts(cx);
        second.update(cx, |drafts, _| {
            assert_eq!(shown(drafts, "a"), ("héllo".into(), 1..3));
            assert_eq!(shown(drafts, "b"), ("two".into(), 0..0));
            assert!(drafts.get("c").is_none());
            assert!(drafts.get("a").unwrap().attachments.is_empty());
            drafts.prune(|agent| agent == "b");
        });
        drafts(cx).read_with(cx, |drafts, _| {
            assert!(drafts.get("a").is_none());
            assert_eq!(shown(drafts, "b").0, "two");
        });
        // Another server's conversations are its own.
        cx.new(|cx| Drafts::new("http://localhost:2", cx))
            .read_with(cx, |drafts, _| assert!(drafts.get("b").is_none()));
    }

    #[gpui::test]
    fn an_unreadable_file_is_replaced_on_the_next_change(cx: &mut TestAppContext) {
        let folder = Folder::new("corrupt");
        cx.update(|cx| cx.set_global(DataDir(folder.0.clone())));
        let path = drafts(cx).read_with(cx, |drafts, _| drafts.file.clone().unwrap());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{nope").unwrap();
        drafts(cx).update(cx, |drafts, _| {
            assert!(drafts.drafts.is_empty());
            drafts.edit("a", "fresh".into(), 5..5);
        });
        // A selection that doesn't fit the text falls back to its end.
        let text = fs::read_to_string(&path).unwrap().replace("\"end\":5", "\"end\":9");
        fs::write(&path, text).unwrap();
        drafts(cx).read_with(cx, |drafts, _| assert_eq!(shown(drafts, "a"), ("fresh".into(), 5..5)));
    }

    #[gpui::test]
    fn a_failed_send_is_put_back_unless_written_over(cx: &mut TestAppContext) {
        drafts(cx).update(cx, |drafts, cx| {
            drafts.edit("a", "first".into(), 2..2);
            drafts.attach("a", vec![file("a.txt")], cx);
            let taken = drafts.take("a", cx);
            assert_eq!(shown(drafts, "a"), (String::new(), 0..0));
            assert!(drafts.get("a").unwrap().attachments.is_empty());
            drafts.restore("a", taken.clone(), cx);
            assert_eq!(shown(drafts, "a"), ("first".into(), 5..5));
            assert_eq!(drafts.get("a").unwrap().attachments.len(), 1);

            drafts.take("a", cx);
            drafts.edit("a", "second".into(), 6..6);
            drafts.restore("a", taken, cx);
            assert_eq!(shown(drafts, "a").0, "second");
            assert_eq!(drafts.get("a").unwrap().attachments.len(), 1);
        });
    }

    #[gpui::test]
    fn history_is_browsed_from_an_empty_text(cx: &mut TestAppContext) {
        let history = ["third", "second", "first"].map(String::from);
        drafts(cx).update(cx, |drafts, cx| {
            let mut step = |drafts: &mut Drafts, older| drafts.browse("a", &history, older, cx);
            assert!(!step(drafts, false));
            for text in ["third", "second", "first", "first"] {
                assert!(step(drafts, true));
                assert_eq!(shown(drafts, "a"), (text.into(), 0..0));
            }
            // Newer only from the end.
            assert!(!step(drafts, false));
            drafts.edit("a", "first edited".into(), 12..12);
            for text in ["second", "third", ""] {
                assert!(step(drafts, false));
                assert_eq!(shown(drafts, "a"), (text.into(), text.len()..text.len()));
            }
            assert!(!step(drafts, false));

            // A draft is left alone, as is a selection.
            drafts.edit("a", "mine".into(), 0..0);
            assert!(!step(drafts, true));
            drafts.edit("a", String::new(), 0..0);
            assert!(step(drafts, true));
            drafts.edit("a", "third".into(), 0..2);
            assert!(!step(drafts, true));
        });
        let empty: [String; 0] = [];
        drafts(cx).update(cx, |drafts, cx| assert!(!drafts.browse("a", &empty, true, cx)));
    }

    #[gpui::test]
    fn an_editor_text_request_is_applied_once(cx: &mut TestAppContext) {
        let request = |text: &str, nonce| EditorText { text: text.into(), nonce };
        drafts(cx).update(cx, |drafts, cx| {
            // Made before the conversation was opened.
            drafts.apply_editor_text("a", Some(&request("old", 1)), cx);
            assert_eq!(shown(drafts, "a").0, "");
            drafts.apply_editor_text("a", Some(&request("new", 2)), cx);
            assert_eq!(shown(drafts, "a"), ("new".into(), 3..3));
            drafts.edit("a", "changed".into(), 7..7);
            drafts.apply_editor_text("a", Some(&request("new", 2)), cx);
            assert_eq!(shown(drafts, "a").0, "changed");

            drafts.apply_editor_text("b", None, cx);
            drafts.apply_editor_text("b", Some(&request("first", 1)), cx);
            assert_eq!(shown(drafts, "b").0, "first");
            drafts.take("b", cx);
            drafts.apply_editor_text("b", Some(&request("first", 1)), cx);
            assert_eq!(shown(drafts, "b").0, "");
        });
    }
}
