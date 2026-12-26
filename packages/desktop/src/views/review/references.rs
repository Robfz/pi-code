//! From lines picked in a diff or a file to a reference in the composer.

use gpui_kit::*;
use pi_code_client::protocol::FileDiff;
use pi_code_client::refs::{CodeRef, format_code_ref};

use crate::store::Store;
use crate::views::lines::{LineSelection, Side};
use crate::views::panels::is_narrow;
use crate::views::show_error;

/// The commits of a diff's sides, shortened. None for the folder as it is on disk, or no commit at all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Revs {
    pub old: Option<String>,
    pub new: Option<String>,
    /// The new side isn't on disk: it is the head of a pull request.
    pub is_pinned: bool,
}

/// The reference to lines of a changed file. It names a commit where they may not be those on disk: on the
/// old side, and on a new side that is a commit which the file on disk differs from.
pub fn change_reference(file: &FileDiff, revs: &Revs, lines: LineSelection) -> CodeRef {
    let LineSelection { side, start, end } = lines;
    let (path, rev) = match side {
        Side::Old => (file.old_path.as_ref().unwrap_or(&file.path), revs.old.clone()),
        Side::New => (&file.path, revs.new.clone().filter(|_| revs.is_pinned || file.worktree_changed)),
    };
    CodeRef { path: path.clone(), start, end, rev }
}

/// Puts the reference in the composer of the open conversation, which gets the focus. In a narrow window the
/// pane gives way to the conversation.
pub fn add_reference(store: &Entity<Store>, reference: &CodeRef, window: &mut Window, cx: &mut App) {
    let Some(text) = format_code_ref(reference) else {
        return show_error("Paths containing quotes or line breaks can't be referenced.", window, cx);
    };
    let is_narrow = is_narrow(window);
    store.update(cx, |store, cx| {
        let Some(agent) = store.conversation.as_ref().map(|conversation| &conversation.agent_id) else {
            return;
        };
        store.drafts.update(cx, |drafts, cx| drafts.insert_reference(agent, &text, cx));
        if is_narrow {
            store.review.update(cx, |review, cx| review.close_pane(agent, cx));
        }
    });
}

#[cfg(test)]
mod tests {
    use pi_code_client::protocol::{FileDiff, FileStatus};
    use pi_code_client::refs::format_code_ref;

    use super::{LineSelection, Revs, Side, change_reference};

    #[test]
    fn a_reference_names_a_commit_where_the_lines_may_not_be_on_disk() {
        let file = |old_path: Option<&str>, worktree_changed| FileDiff {
            path: "src/new.ts".into(),
            old_path: old_path.map(Into::into),
            status: FileStatus::Modified,
            patch: None,
            binary: false,
            too_large: false,
            worktree_changed,
        };
        let revs = |new: Option<&str>, is_pinned| Revs {
            old: Some("aaaaaaa".into()),
            new: new.map(Into::into),
            is_pinned,
        };
        let text = |file: &FileDiff, revs: &Revs, side| {
            format_code_ref(&change_reference(file, revs, LineSelection { side, start: 3, end: 4 })).unwrap()
        };
        let (disk, head, pr) = (revs(None, false), revs(Some("bbbbbbb"), false), revs(Some("ccccccc"), true));
        let changed = file(Some("src/old.ts"), false);
        assert_eq!(text(&changed, &disk, Side::New), "@src/new.ts:3-4");
        assert_eq!(text(&changed, &disk, Side::Old), "@aaaaaaa:./src/old.ts:3-4");
        assert_eq!(text(&file(None, false), &disk, Side::Old), "@aaaaaaa:./src/new.ts:3-4");
        // The new side is HEAD.
        assert_eq!(text(&changed, &head, Side::New), "@src/new.ts:3-4");
        assert_eq!(text(&file(None, true), &head, Side::New), "@bbbbbbb:./src/new.ts:3-4");
        assert_eq!(text(&changed, &pr, Side::New), "@ccccccc:./src/new.ts:3-4");
        // Without commits there is nothing to name.
        assert_eq!(text(&changed, &Revs::default(), Side::Old), "@src/old.ts:3-4");
    }
}
