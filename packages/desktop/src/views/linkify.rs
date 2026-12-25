//! Plain text with its URLs as links.

use std::ops::Range;

use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;

use crate::web_url::WebUrl;

/// The URLs in `text` that can be opened, without the punctuation after them.
fn url_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find("http").map(|at| from + at) {
        let rest = &text[start..];
        let end = rest.find(|c: char| c.is_whitespace() || "<>\"'`".contains(c)).unwrap_or(rest.len());
        let url = &rest[..end];
        from = start + end;
        let Some(scheme) = ["https://", "http://"].into_iter().find(|scheme| url.starts_with(scheme)) else {
            from = start + "http".len();
            continue;
        };
        let trimmed = url.trim_end_matches(|c| ").,;:!?]}>".contains(c));
        // A closing parenthesis that balances one inside the URL is part of it.
        let balanced = url[trimmed.len()..].starts_with(')') && trimmed.contains('(');
        let length = trimmed.len() + usize::from(balanced);
        if length > scheme.len() && WebUrl::parse(&url[..length]).is_some() {
            ranges.push(start..start + length);
        }
    }
    ranges
}

/// `text` with its URLs clickable, over a button to copy each of them.
pub fn linkified(id: &'static str, text: &SharedString, cx: &App) -> impl IntoElement + use<> {
    let ranges = url_ranges(text);
    let urls: Vec<SharedString> = ranges.iter().map(|range| text[range.clone()].to_owned().into()).collect();
    let link = HighlightStyle {
        color: Some(cx.theme().link),
        underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }),
        ..Default::default()
    };
    let styled =
        StyledText::new(text.clone()).with_highlights(ranges.iter().map(|range| (range.clone(), link)));
    let buttons = urls
        .iter()
        .enumerate()
        .map(|(ix, url)| Clipboard::new((id, ix)).label("Copy link").tooltip(url.clone()).value(url.clone()));
    let copy = (!urls.is_empty()).then(|| h_flex().flex_wrap().gap_1().children(buttons));
    let text = InteractiveText::new(id, styled).on_click(ranges, move |ix, _, cx| {
        if let Some(WebUrl { url, .. }) = WebUrl::parse(&urls[ix]) {
            cx.open_url(&url);
        }
    });
    v_flex().min_w_0().gap_1().child(text).children(copy)
}

#[cfg(test)]
mod tests {
    use super::url_ranges;

    #[test]
    fn finds_urls_without_trailing_punctuation() {
        let urls = |text: &'static str| -> Vec<&str> {
            url_ranges(text).into_iter().map(|range| &text[range]).collect()
        };
        assert_eq!(
            urls("Open https://a.example/x?y=1, then (http://b.example)."),
            ["https://a.example/x?y=1", "http://b.example"]
        );
        assert_eq!(
            urls("https://en.wikipedia.org/wiki/Pi_(letter)."),
            ["https://en.wikipedia.org/wiki/Pi_(letter)"]
        );
        assert!(urls("httpd, https:// and http, https://bank.example@b.example").is_empty());
    }
}
