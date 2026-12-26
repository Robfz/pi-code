//! The dialog that asks before a conversation is deleted.

use gpui_kit::*;

use super::confirmation::{Question, ask, name_in_title};
use super::show_error;
use crate::store::{DeleteTarget, Store};
use crate::visible::visible_lines;

/// Asks whether to delete the conversation, called `title`, and has `Store::delete` do it.
pub fn confirm(
    target: DeleteTarget,
    title: SharedString,
    store: &Entity<Store>,
    window: &mut Window,
    cx: &mut App,
) {
    let question = Question {
        title: format!("Delete {}?", name_in_title(&title)).into(),
        text: vec!["It moves to the Trash, and pi stops if it's running.".into()],
        confirm: "Delete",
    };
    let store = store.clone();
    ask(question, window, cx, move |window, cx| {
        let deleted = store.update(cx, |store, cx| store.delete(&target, cx));
        window
            .spawn(cx, async move |cx| {
                if let Err(error) = deleted.await {
                    let _ = cx.update(|window, cx| {
                        show_error(visible_lines(&error.to_string()), window, cx);
                    });
                }
            })
            .detach();
    });
}
