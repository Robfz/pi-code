//! Markdown of any length in a body: search results, and pages as they were fetched.

use gpui_kit::*;

use crate::tools::Body;

/// A longer text, in bytes, fills any box it is shown in, even when much of it are URLs, which don't
/// show. Only the part in sight is laid out.
const FILLS_BOX: usize = 8 * 1024;

/// The Markdown `name` of the body, no higher than `max_height`: it scrolls inside.
pub fn scrolled_markdown(name: &str, text: SharedString, max_height: Pixels, body: &Body, cx: &App) -> Div {
    let is_long = text.len() > FILLS_BOX;
    let view = body.markdown(name, text, cx);
    if is_long {
        return div().h(max_height).child(view.scrollable(true));
    }
    let area = div().id(body.id(&format!("{name}-area"))).max_h(max_height).overflow_y_scroll();
    div().child(area.child(view))
}
