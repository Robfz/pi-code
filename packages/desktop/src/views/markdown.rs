//! Markdown as the transcript shows it: answers, and what is inside bodies and cards.

use gpui_kit::component::text::TextView;
use gpui_kit::*;

use crate::store::Store;
use crate::tools::web_access::is_web_url;

/// The Markdown `text`, in the size of the text around it. A long or streaming one has a view that the
/// conversation holds under `key` (`Conversation::view`).
pub fn markdown(key: SharedString, text: SharedString, store: &Entity<Store>, cx: &App) -> TextView {
    let conversation = store.read(cx).conversation.as_ref();
    let view = match conversation.and_then(|conversation| conversation.view(&key)) {
        Some(view) => TextView::new(view),
        None => TextView::markdown(key, text),
    };
    // The kit opens a link of any scheme: one to a file or an app stays text.
    view.link(|link, _| is_web_url(&link.url).then(|| link.clone()))
}
