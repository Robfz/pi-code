//! Characters that change how a text reads without being seen: they can make a command, a path or a URL
//! look like another. On a line they show as escapes; what is copied has them as they are.

use gpui_kit::SharedString;

/// Whether the character is one of them: controls, marks of direction, and those without any width.
pub fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// The characters of the text with their places, and whether each is to be shown as its `escape`. Tabs
/// aren't.
pub fn places(text: &str) -> impl Iterator<Item = (usize, char, bool)> {
    let mut before = None;
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (at, c) = chars.next()?;
        // It makes one emoji of two.
        let joins = |c: Option<char>| c.is_some_and(|c| c >= '\u{2190}' && !is_invisible(c));
        let is_joiner = c == '\u{200d}' && joins(before) && joins(chars.peek().map(|(_, c)| *c));
        before = Some(c);
        Some((at, c, is_invisible(c) && !is_joiner && c != '\t'))
    })
}

/// Whether nothing in the text is a tab or needs an escape.
pub fn is_plain(text: &str) -> bool {
    text.bytes().all(|byte| (b' '..=b'~').contains(&byte)) || !text.contains(is_invisible)
}

/// How an invisible character is shown: `\u{202e}`.
pub fn escape(c: char) -> String {
    format!("\\u{{{:x}}}", u32::from(c))
}

/// A text for a line of its own: with escapes, and tabs as spaces.
pub fn visible(text: impl Into<SharedString>) -> SharedString {
    let text = text.into();
    if is_plain(&text) {
        return text;
    }
    let mut visible = String::with_capacity(text.len() + 16);
    for (_, c, is_escaped) in places(&text) {
        match c {
            '\t' => visible.push(' '),
            _ if is_escaped => visible.push_str(&escape(c)),
            _ => visible.push(c),
        }
    }
    visible.into()
}

/// A text of several lines, such as what git says of a failure: each as `visible` has it.
pub fn visible_lines(text: &str) -> SharedString {
    let lines: Vec<_> = text.lines().map(|line| visible(line.to_owned())).collect();
    lines.join("\n").into()
}

#[cfg(test)]
mod tests {
    use super::{visible, visible_lines};

    #[test]
    fn lines_stay_lines() {
        assert_eq!(&*visible_lines("fatal: a\u{202e}b\r\n\ttry again\n"), "fatal: a\\u{202e}b\n try again");
    }

    #[test]
    fn what_doesnt_show_is_escaped() {
        for (text, expected) in [
            ("rm -rf\tñ 日本 العربية", "rm -rf ñ 日本 العربية"),
            ("a\u{202e}gnp.exe", "a\\u{202e}gnp.exe"),
            ("pay\u{200b}pal\r\u{1b}[8m", "pay\\u{200b}pal\\u{d}\\u{1b}[8m"),
            ("\u{e0061}\u{feff}", "\\u{e0061}\\u{feff}"),
            ("👩\u{200d}💻 ❤\u{fe0f}", "👩\u{200d}💻 ❤\u{fe0f}"),
            ("a\u{200d}b", "a\\u{200d}b"),
        ] {
            assert_eq!(&*visible(text), expected);
        }
    }
}
