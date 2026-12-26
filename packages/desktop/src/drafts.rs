//! Composer drafts, one per conversation: a port of `packages/web/src/store/drafts.ts`. Text and
//! selection are written to a file on every change, so they survive a restart, as does the text of a
//! message until the server has it; attachments last as long as the app.

use std::collections::HashMap;
use std::mem;
use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Context, EventEmitter};
use pi_code_client::live::EditorText;
use pi_code_client::log;
use pi_code_client::refs::is_space;
use serde::{Deserialize, Serialize};

use crate::attachments::Attachment;
use crate::data_dir;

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
    /// The messages on their way to the server, oldest first.
    sending: Vec<Sent>,
    /// The messages that failed to be sent and that `text` started with when the last one did, oldest
    /// first.
    returned: Vec<(u64, String)>,
}

#[derive(Clone)]
struct Sent {
    /// Grows with every message.
    id: u64,
    text: String,
    attachments: Vec<Attachment>,
}

/// What is written of a draft.
#[derive(Deserialize, Serialize)]
struct Stored {
    text: String,
    selection: Range<usize>,
}

/// A conversation's text was changed by something else than typing in the composer.
pub struct Replaced {
    pub agent: String,
    /// The user asked for it, to go on from there.
    pub focus: bool,
    /// What was put in the place of the selection, when nothing else changed.
    pub inserted: Option<String>,
}

pub struct Drafts {
    drafts: HashMap<String, Draft>,
    next_id: u64,
    file: Option<PathBuf>,
}

const BREAK: &str = "\n\n";

/// The texts one under the other, without the blank ones.
pub fn join<'a>(texts: impl IntoIterator<Item = &'a str>) -> String {
    texts.into_iter().filter(|text| !text.trim().is_empty()).collect::<Vec<_>>().join(BREAK)
}

impl EventEmitter<Replaced> for Drafts {}

fn caret_at(offset: usize) -> Range<usize> {
    offset..offset
}

impl Drafts {
    /// The drafts of the conversations on the server at `origin`.
    pub fn new(origin: &str, cx: &App) -> Self {
        let file = data_dir::file("drafts", origin, cx);
        Self { drafts: file.as_deref().map(read).unwrap_or_default(), next_id: 0, file }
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
        cx.emit(Replaced { agent: agent.to_owned(), focus: true, inserted: None });
        cx.notify();
    }

    /// Replaces the text; the caret goes to its end.
    pub fn replace(&mut self, agent: &str, text: String, cx: &mut Context<Self>) {
        self.draft(agent).history_index = None;
        let caret = caret_at(text.len());
        self.set(agent, text, caret, cx);
    }

    /// Puts a reference in the place of the selection, with a space on each side that has none. The caret
    /// goes after it.
    pub fn insert_reference(&mut self, agent: &str, reference: &str, cx: &mut Context<Self>) {
        let Draft { text, selection, .. } = self.draft(agent);
        let (before, after) = (&text[..selection.start], &text[selection.end..]);
        let ahead = if before.chars().next_back().is_none_or(is_space) { "" } else { " " };
        let behind = if after.chars().next().is_some_and(is_space) { "" } else { " " };
        let inserted = format!("{ahead}{reference}{behind}");
        let (text, caret) = (format!("{before}{inserted}{after}"), caret_at(before.len() + inserted.len()));
        self.edit(agent, text, caret);
        cx.emit(Replaced { agent: agent.to_owned(), focus: true, inserted: Some(inserted) });
        cx.notify();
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

    /// Gives what is written for a conversation to the one that goes on with its session, unless something is
    /// written there.
    pub fn hand_over(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        let is_written = |draft: &Draft| !draft.text.is_empty() || !draft.attachments.is_empty();
        if from == to || self.get(to).is_some_and(is_written) {
            return;
        }
        let Some(Draft { text, selection, attachments, .. }) = self.drafts.remove(from) else { return };
        self.draft(to).attachments = attachments;
        self.set(to, text, selection, cx);
    }

    /// Empties the draft to send it. Returns the message's id, for `delivered` or `restore`.
    pub fn take(&mut self, agent: &str, cx: &mut Context<Self>) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let draft = self.draft(agent);
        let (text, attachments) = (mem::take(&mut draft.text), mem::take(&mut draft.attachments));
        draft.sending.push(Sent { id, text, attachments });
        draft.returned.clear();
        self.replace(agent, String::new(), cx);
        id
    }

    /// Forgets a message that the server has.
    pub fn delivered(&mut self, agent: &str, id: u64) {
        if let Some(draft) = self.drafts.get_mut(agent) {
            draft.sending.retain(|sent| sent.id != id);
            self.save();
        }
    }

    /// Puts a message that failed to be sent ahead of what was written since, under those sent before
    /// it that failed too.
    pub fn restore(&mut self, agent: &str, id: u64, cx: &mut Context<Self>) {
        let Some(draft) = self.drafts.get_mut(agent) else { return };
        let Some(ix) = draft.sending.iter().position(|sent| sent.id == id) else { return };
        let sent = draft.sending.remove(ix);
        draft.attachments.extend(sent.attachments);
        // In the order they were attached.
        draft.attachments.sort_by_key(|attachment| attachment.key);

        let ahead = join(draft.returned.iter().map(|(_, text)| text.as_str()));
        let written = match draft.text.strip_prefix(&ahead) {
            Some("") => "",
            Some(rest) if !ahead.is_empty() && rest.starts_with(BREAK) => &rest[BREAK.len()..],
            _ => {
                draft.returned.clear();
                &draft.text
            }
        };
        let under = draft.returned.partition_point(|(other, _)| *other < id);
        draft.returned.insert(under, (id, sent.text));
        let returned = |count| draft.returned[..count].iter().map(|(_, text)| text.as_str());
        let text = join(returned(draft.returned.len()).chain([written]));
        // The caret stays where it is in what surrounds the message.
        let (start, grown) = (join(returned(under)).len(), text.len().saturating_sub(draft.text.len()));
        let moved = |at: usize| if at >= start { at + grown } else { at };
        draft.selection = moved(draft.selection.start)..moved(draft.selection.end);
        draft.text = text;
        draft.history_index = None;
        self.save();
        cx.emit(Replaced { agent: agent.to_owned(), focus: false, inserted: None });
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
            && let Err(error) = data_dir::write(file, &stored(&self.drafts))
        {
            log::error(format_args!("drafts: {error}"));
        }
    }
}

fn read(file: &Path) -> HashMap<String, Draft> {
    let restore = |Stored { text, selection }: Stored| {
        let valid = text.get(selection.clone()).is_some();
        let selection = if valid { selection } else { caret_at(text.len()) };
        Draft { text, selection, ..Draft::default() }
    };
    let stored: HashMap<String, Stored> = data_dir::read(file);
    stored.into_iter().map(|(agent, draft)| (agent, restore(draft))).collect()
}

fn stored(drafts: &HashMap<String, Draft>) -> HashMap<&str, Stored> {
    let store = |draft: &Draft| {
        let (text, selection) = if draft.sending.is_empty() {
            (draft.text.clone(), draft.selection.clone())
        } else {
            let sending = draft.sending.iter().map(|sent| sent.text.as_str());
            let text = join(sending.chain([draft.text.as_str()]));
            let caret = caret_at(text.len());
            (text, caret)
        };
        (!text.is_empty()).then_some(Stored { text, selection })
    };
    drafts.iter().filter_map(|(agent, draft)| Some((agent.as_str(), store(draft)?))).collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::attachments::Content;
    use crate::data_dir::TestDir;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    fn drafts(cx: &mut TestAppContext) -> Entity<Drafts> {
        cx.new(|cx| Drafts::new("http://localhost:1", cx))
    }

    fn shown(drafts: &Drafts, agent: &str) -> (String, Range<usize>) {
        drafts.get(agent).map(|d| (d.text.clone(), d.selection.clone())).unwrap_or_default()
    }

    fn file(key: u64) -> Attachment {
        Attachment { key, name: "a.txt".into(), content: Content::Text("x".into()) }
    }

    #[gpui::test]
    fn drafts_are_kept_per_conversation_and_across_restarts(cx: &mut TestAppContext) {
        let _folder = TestDir::new("drafts-restart", cx);
        let first = drafts(cx);
        first.update(cx, |drafts, cx| {
            drafts.edit("a", "héllo".into(), 1..3);
            drafts.edit("b", "two".into(), 0..0);
            drafts.edit("c", "sent".into(), 4..4);
            let sent = drafts.take("c", cx);
            drafts.delivered("c", sent);
            drafts.attach("a", vec![file(0)], cx);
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
    fn a_draft_goes_to_the_conversation_that_goes_on(cx: &mut TestAppContext) {
        let _folder = TestDir::new("drafts-hand-over", cx);
        drafts(cx).update(cx, |drafts, cx| {
            drafts.edit("a", "héllo".into(), 1..3);
            drafts.attach("a", vec![file(0)], cx);
            drafts.hand_over("a", "b", cx);
            assert!(drafts.get("a").is_none());
            assert_eq!(shown(drafts, "b"), ("héllo".into(), 1..3));
            assert_eq!(drafts.get("b").unwrap().attachments.len(), 1);
            // What is written there stays, as does one for itself.
            drafts.edit("c", "mine".into(), 4..4);
            drafts.hand_over("b", "c", cx);
            drafts.hand_over("c", "c", cx);
            drafts.hand_over("none", "c", cx);
            assert_eq!(shown(drafts, "c").0, "mine");
            assert_eq!(shown(drafts, "b").0, "héllo");
        });
        drafts(cx).read_with(cx, |drafts, _| assert_eq!(shown(drafts, "b").0, "héllo"));
    }

    #[gpui::test]
    fn an_unreadable_file_is_replaced_on_the_next_change(cx: &mut TestAppContext) {
        let _folder = TestDir::new("drafts-corrupt", cx);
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
    fn a_message_being_sent_survives_a_restart(cx: &mut TestAppContext) {
        let _folder = TestDir::new("drafts-sending", cx);
        let first = drafts(cx);
        let sent = first.update(cx, |drafts, cx| {
            drafts.edit("a", "sent".into(), 1..1);
            let sent = drafts.take("a", cx);
            assert_eq!(shown(drafts, "a").0, "");
            sent
        });
        drafts(cx).read_with(cx, |drafts, _| assert_eq!(shown(drafts, "a"), ("sent".into(), 4..4)));
        first.update(cx, |drafts, _| drafts.edit("a", "next".into(), 0..0));
        drafts(cx).read_with(cx, |drafts, _| assert_eq!(shown(drafts, "a").0, "sent\n\nnext"));
        first.update(cx, |drafts, _| drafts.delivered("a", sent));
        drafts(cx).read_with(cx, |drafts, _| assert_eq!(shown(drafts, "a"), ("next".into(), 0..0)));
    }

    #[gpui::test]
    fn a_failed_send_goes_ahead_of_what_was_written_since(cx: &mut TestAppContext) {
        drafts(cx).update(cx, |drafts, cx| {
            drafts.edit("a", "first".into(), 2..2);
            drafts.attach("a", vec![file(1)], cx);
            let sent = drafts.take("a", cx);
            assert_eq!(shown(drafts, "a"), (String::new(), 0..0));
            assert!(drafts.get("a").unwrap().attachments.is_empty());
            drafts.restore("a", sent, cx);
            assert_eq!(shown(drafts, "a"), ("first".into(), 5..5));
            assert_eq!(drafts.get("a").unwrap().attachments.len(), 1);

            let sent = drafts.take("a", cx);
            drafts.edit("a", "second".into(), 3..4);
            drafts.attach("a", vec![file(2)], cx);
            drafts.restore("a", sent, cx);
            assert_eq!(shown(drafts, "a"), ("first\n\nsecond".into(), 10..11));
            let keys: Vec<_> = drafts.get("a").unwrap().attachments.iter().map(|a| a.key).collect();
            assert_eq!(keys, [1, 2]);
            // Settled: neither has an effect any more.
            drafts.restore("a", sent, cx);
            drafts.delivered("a", sent);
            assert_eq!(shown(drafts, "a").0, "first\n\nsecond");
        });
    }

    #[gpui::test]
    fn failed_sends_keep_their_order(cx: &mut TestAppContext) {
        for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            drafts(cx).update(cx, |drafts, cx| {
                let sent = ["one", "two", "three"].map(|text| {
                    drafts.edit("a", text.into(), 0..0);
                    drafts.take("a", cx)
                });
                drafts.edit("a", "é typed".into(), 2..2);
                for ix in order {
                    drafts.restore("a", sent[ix], cx);
                }
                let (text, selection) = shown(drafts, "a");
                assert_eq!(text, "one\n\ntwo\n\nthree\n\né typed", "{order:?}");
                assert_eq!(&text[selection.start..], " typed");
            });
        }
        // One edited since is part of what was written.
        drafts(cx).update(cx, |drafts, cx| {
            let sent = ["one", "two"].map(|text| {
                drafts.edit("a", text.into(), 0..0);
                drafts.take("a", cx)
            });
            drafts.restore("a", sent[0], cx);
            drafts.edit("a", "one, edited".into(), 0..0);
            drafts.restore("a", sent[1], cx);
            assert_eq!(shown(drafts, "a").0, "two\n\none, edited");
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
    fn a_reference_goes_in_the_place_of_the_selection(cx: &mut TestAppContext) {
        for (text, selection, expected) in [
            ("", 0..0, "@a.ts:3 |"),
            ("see", 3..3, "see @a.ts:3 |"),
            ("see ", 4..4, "see @a.ts:3 |"),
            ("see\n", 4..4, "see\n@a.ts:3 |"),
            ("é now", 2..2, "é @a.ts:3| now"),
            ("énow", 2..2, "é @a.ts:3 |now"),
            ("see this now", 4..8, "see @a.ts:3| now"),
        ] {
            drafts(cx).update(cx, |drafts, cx| {
                drafts.edit("a", text.into(), selection);
                drafts.insert_reference("a", "@a.ts:3", cx);
                let caret = expected.find('|').unwrap();
                assert_eq!(shown(drafts, "a"), (expected.replace('|', ""), caret..caret));
            });
        }
        drafts(cx).update(cx, |drafts, cx| {
            drafts.browse("a", &["recalled".into()], true, cx);
            drafts.attach("a", vec![file(0)], cx);
            drafts.insert_reference("a", "@a.ts:3", cx);
            let draft = drafts.get("a").unwrap();
            assert_eq!(draft.text, "@a.ts:3 recalled");
            assert_eq!((draft.history_index, draft.attachments.len()), (Some(0), 1));
        });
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
