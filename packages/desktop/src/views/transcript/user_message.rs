//! What the user said: a bubble on the column's right edge.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::Content;
use pi_code_client::user_message::UserMessage;

use super::RowContext;
use crate::views::images::images;
use crate::views::look::{BODY, BODY_LINE, LABEL_COLUMN, Look};
use crate::views::selectable;

/// The largest an image is.
const MAX_IMAGE: Size<Pixels> = size(px(528.), px(80.));

/// Longest text shown, in bytes.
const MAX_TEXT: usize = 20_000;

pub fn render(
    row: &RowContext,
    content: &Content,
    pending: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let look = Look::of(cx);
    let text = clip_message(&content.text());
    let images = images(&row.body, content, MAX_IMAGE, window, cx);
    let bubble = v_flex()
        .max_w(px(560.))
        .min_w_0()
        .rounded(px(24.))
        .rounded_tr(px(8.))
        .bg(look.user_message)
        .px_4()
        .py_3()
        .text_size(BODY)
        .line_height(BODY_LINE)
        .when(pending, |bubble| bubble.opacity(0.7))
        .gap_2()
        .children(images)
        .when(!text.is_empty(), |bubble| bubble.child(selectable(&row.key, &text)));
    div().flex().justify_end().pl(LABEL_COLUMN).child(bubble).into_any_element()
}

fn clip(text: &str) -> String {
    if text.len() <= MAX_TEXT {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(MAX_TEXT);
    format!("{}\n… {} more bytes", &text[..end], text.len() - end)
}

/// The attached files come before what was typed, so each is clipped on its own.
fn clip_message(text: &std::sync::Arc<str>) -> SharedString {
    if text.len() <= MAX_TEXT {
        return text.clone().into();
    }
    let (files, typed) = text.split_at(text.len() - UserMessage::split(text).body.len());
    if files.is_empty() { clip(typed) } else { format!("{}\n{}", clip(files).trim_end(), clip(typed)) }.into()
}

#[cfg(test)]
mod tests {
    use super::{MAX_TEXT, clip_message};
    use pi_code_client::user_message::format_file_block;

    #[test]
    fn long_messages_are_clipped() {
        let clipped = |text: String| clip_message(&text.into());
        let short = format!("{}Explain", format_file_block("a.ts", "x"));
        assert_eq!(clipped(short.clone()), short);

        // What was typed stays in sight under a long file.
        let shown = clipped(format!("{}Explain", format_file_block("a.ts", &"é".repeat(MAX_TEXT))));
        assert!(shown.len() < MAX_TEXT + 100);
        assert!(shown.starts_with("<file name=\"a.ts\"") && shown.ends_with(" more bytes\nExplain"));

        let shown = clipped("x".repeat(MAX_TEXT + 7));
        assert_eq!(shown, format!("{}\n… 7 more bytes", "x".repeat(MAX_TEXT)));
    }
}
