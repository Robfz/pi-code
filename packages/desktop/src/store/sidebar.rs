//! The pins and collapsed groups, which are the server's and the same for every client. A change shows at once
//! and is undone when the server refuses it. One request is on its way at a time, so the server gets the
//! changes in their order; those made meanwhile go together in the next.
//!
//! The server tells of a change in the stream before it answers, but the two come over connections of their own,
//! so the answer can be here first. What the stream says until then is older than the change, and doesn't undo it.

use std::collections::{BTreeMap, VecDeque};

use pi_code_client::protocol::{SidebarPatch, SidebarView};

#[derive(Default)]
pub struct SidebarState {
    /// What the server said last.
    known: SidebarView,
    /// `known` with the changes that it has yet to have.
    view: SidebarView,
    /// Changes that the server made, by its answers, and that the stream has yet to tell of, in their order.
    made: VecDeque<SidebarPatch>,
    sending: Option<Sending>,
    waiting: Change,
}

#[derive(Clone, Default)]
struct Change {
    patch: SidebarPatch,
    /// The user asked for some of it, and has to know when it fails.
    is_asked_for: bool,
}

struct Sending {
    change: Change,
    /// The stream told of it before the answer, and may have told of others since.
    is_told: bool,
}

impl SidebarState {
    pub fn view(&self) -> &SidebarView {
        &self.view
    }

    /// Takes what the stream says.
    pub fn set(&mut self, mut known: SidebarView) {
        if let Some(sending) = &mut self.sending {
            sending.is_told |= has(&known, &sending.change.patch);
        }
        while self.made.front().is_some_and(|patch| has(&known, patch)) {
            self.made.pop_front();
        }
        if !self.made.is_empty() {
            known.mains.extend(std::mem::take(&mut self.known.mains));
        }
        self.known = known;
        self.show();
    }

    /// Another stream is asked for, whose baseline has every change answered so far.
    pub fn expect_all(&mut self) {
        for patch in self.made.drain(..) {
            self.known.apply(&patch);
        }
    }

    /// Shows a change that is to be sent.
    pub fn change(&mut self, patch: SidebarPatch, is_asked_for: bool) {
        self.waiting.patch.merge(patch);
        self.waiting.is_asked_for |= is_asked_for;
        self.show();
    }

    /// The changes to send, unless some are on their way or there are none. `answered` has to follow.
    pub fn next(&mut self) -> Option<SidebarPatch> {
        if self.sending.is_some() || self.waiting.patch.is_empty() {
            return None;
        }
        let change = std::mem::take(&mut self.waiting);
        let patch = change.patch.clone();
        self.sending = Some(Sending { change, is_told: false });
        Some(patch)
    }

    /// Takes the answer to the changes that were sent, or None when they were refused. Returns whether the user
    /// asked for them.
    pub fn answered(&mut self, answer: Option<SidebarView>) -> bool {
        let Some(Sending { change: Change { patch, is_asked_for }, is_told }) = self.sending.take() else {
            return false;
        };
        if let Some(answer) = answer.filter(|_| !is_told) {
            // Only what was asked: the stream can be ahead of the answer in the rest.
            let as_answered = |flags: BTreeMap<String, bool>, paths: &[String]| {
                let flag = |path: String| {
                    let on = paths.contains(&path);
                    (path, on)
                };
                flags.into_keys().map(flag).collect()
            };
            let made = SidebarPatch {
                pinned: as_answered(patch.pinned, &answer.pinned),
                collapsed: as_answered(patch.collapsed, &answer.collapsed),
            };
            // The stream doesn't tell of what was so before.
            if !self.made.is_empty() || !has(&self.known, &made) {
                self.made.push_back(made);
            }
            self.known.mains.extend(answer.mains);
        }
        self.show();
        is_asked_for
    }

    fn show(&mut self) {
        self.view = self.known.clone();
        for patch in &self.made {
            self.view.apply(patch);
        }
        if let Some(sending) = &self.sending {
            self.view.apply(&sending.change.patch);
        }
        self.view.apply(&self.waiting.patch);
    }
}

/// Whether the view is so already.
fn has(view: &SidebarView, patch: &SidebarPatch) -> bool {
    let mut changed = view.clone();
    changed.apply(patch);
    changed == *view
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collapsed(paths: &[&str]) -> SidebarView {
        SidebarView { collapsed: paths.iter().map(|path| path.to_string()).collect(), ..Default::default() }
    }

    fn shown(state: &SidebarState) -> Vec<&str> {
        let mut shown: Vec<_> = state.view().collapsed.iter().map(String::as_str).collect();
        shown.sort_unstable();
        shown
    }

    fn collapse(state: &mut SidebarState, path: &str, is_collapsed: bool) -> Option<SidebarPatch> {
        state.change(SidebarPatch::collapse(path, is_collapsed), true);
        state.next()
    }

    #[test]
    fn changes_go_one_request_after_the_other() {
        let mut state = SidebarState::default();
        assert_eq!(collapse(&mut state, "/a", true), Some(SidebarPatch::collapse("/a", true)));
        assert_eq!(collapse(&mut state, "/b", true), None);
        assert_eq!(collapse(&mut state, "/a", false), None);
        assert_eq!(shown(&state), ["/b"]);
        assert!(state.answered(Some(collapsed(&["/a"]))));
        assert_eq!(shown(&state), ["/b"]);
        let mut both = SidebarPatch::collapse("/a", false);
        both.merge(SidebarPatch::collapse("/b", true));
        assert_eq!(state.next(), Some(both));
        state.answered(Some(collapsed(&["/b"])));
        assert_eq!(shown(&state), ["/b"]);
        assert_eq!(state.next(), None);
    }

    #[test]
    fn a_refused_change_is_undone_and_no_other() {
        let mut state = SidebarState::default();
        state.set(collapsed(&["/z"]));
        collapse(&mut state, "/a", true);
        collapse(&mut state, "/b", true);
        // Another client's.
        state.set(collapsed(&["/z", "/c"]));
        assert_eq!(shown(&state), ["/a", "/b", "/c", "/z"]);
        assert!(state.answered(None));
        assert_eq!(shown(&state), ["/b", "/c", "/z"]);
        state.next();
        state.answered(Some(collapsed(&["/z", "/c", "/b"])));
        assert_eq!(shown(&state), ["/b", "/c", "/z"]);
    }

    #[test]
    fn what_the_stream_says_between_a_change_and_its_answer_holds() {
        // Before the change got there.
        let mut state = SidebarState::default();
        collapse(&mut state, "/a", true);
        state.set(collapsed(&["/b"]));
        assert_eq!(shown(&state), ["/a", "/b"]);
        state.answered(Some(collapsed(&["/b", "/a"])));
        assert_eq!(shown(&state), ["/a", "/b"]);
        // The change, and then one that undoes it.
        collapse(&mut state, "/c", true);
        state.set(collapsed(&["/a", "/b", "/c"]));
        state.set(collapsed(&["/a", "/b"]));
        state.answered(Some(collapsed(&["/a", "/b", "/c"])));
        assert_eq!(shown(&state), ["/a", "/b"]);
    }

    #[test]
    fn what_the_stream_said_before_a_change_that_is_answered_doesnt_undo_it() {
        let mut state = SidebarState::default();
        let mut change = |path, is_collapsed, answer: &[&str]| {
            collapse(&mut state, path, is_collapsed);
            state.answered(Some(collapsed(answer)));
        };
        change("/a", true, &["/a"]);
        change("/b", true, &["/a", "/b"]);
        change("/a", false, &["/b"]);
        // Another client's, and then each of these.
        for said in [&["/z"][..], &["/z", "/a"], &["/z", "/a", "/b"], &["/z", "/b"]] {
            state.set(collapsed(said));
            assert_eq!(shown(&state), ["/b", "/z"], "after {said:?}");
        }
        // From there on the stream has the word.
        state.set(collapsed(&["/a"]));
        assert_eq!(shown(&state), ["/a"]);
    }

    #[test]
    fn a_change_that_changed_nothing_holds_nothing() {
        let mut state = SidebarState::default();
        state.set(collapsed(&["/a"]));
        collapse(&mut state, "/a", true);
        state.answered(Some(collapsed(&["/a"])));
        state.set(SidebarView::default());
        assert!(shown(&state).is_empty());
    }

    #[test]
    fn a_new_stream_begins_after_the_answers() {
        let mut state = SidebarState::default();
        collapse(&mut state, "/a", true);
        state.answered(Some(collapsed(&["/a"])));
        state.expect_all();
        assert_eq!(shown(&state), ["/a"]);
        // Another client opened it before the baseline.
        state.set(SidebarView::default());
        assert!(shown(&state).is_empty());
    }

    #[test]
    fn a_folder_that_is_gone_stays_as_the_server_has_it() {
        let mut state = SidebarState::default();
        collapse(&mut state, "/gone", true);
        state.answered(Some(SidebarView::default()));
        assert!(shown(&state).is_empty());
    }

    #[test]
    fn a_pin_brings_its_main_checkout() {
        let mut state = SidebarState::default();
        state.change(SidebarPatch::pin("/a", true), false);
        state.next();
        let mains = [("/a".to_owned(), "/a/main".to_owned())].into();
        let answer = SidebarView { pinned: vec!["/a".into()], mains, ..Default::default() };
        assert!(!state.answered(Some(answer.clone())));
        assert_eq!(state.view(), &answer);
        state.set(SidebarView::default());
        assert_eq!(state.view(), &answer);
    }
}
