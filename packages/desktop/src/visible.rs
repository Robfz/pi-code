//! Characters that change how a text reads without being seen: they can make a command, a path or a URL
//! look like another. On a line they show as escapes; what is copied has them as they are.

use gpui_kit::SharedString;

/// Whether the character is one of them: controls, and what Unicode says not to show where it isn't known
/// (`Default_Ignorable_Code_Point`), such as marks of direction and variation selectors.
pub fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// Whether the character is an emoji, or a sign that can be shown as one.
fn is_pictograph(c: char) -> bool {
    matches!(c,
        '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}' | '\u{2190}'..='\u{21ff}'
        | '\u{2300}'..='\u{23ff}' | '\u{2460}'..='\u{24ff}' | '\u{25a0}'..='\u{27bf}'
        | '\u{2900}'..='\u{297f}' | '\u{2b00}'..='\u{2bff}' | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}'
        | '\u{1f000}'..='\u{1faff}')
}

/// The characters of the text with their places, and whether each is to be shown as its `escape`. Tabs
/// aren't, nor what is a part of an emoji.
pub fn places(text: &str) -> impl Iterator<Item = (usize, char, bool)> {
    // The last character, and whether an emoji ends with it.
    let mut before = (' ', false);
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (at, c) = chars.next()?;
        let next = chars.peek().map(|(_, c)| *c);
        let is_of_emoji = match c {
            // Shows the character before it in colour, or on a key.
            '\u{fe0f}' => {
                is_pictograph(before.0)
                    || matches!(before.0, '0'..='9' | '#' | '*') && next == Some('\u{20e3}')
            }
            // Makes one emoji of two.
            '\u{200d}' => before.1 && next.is_some_and(is_pictograph),
            _ => false,
        };
        let ends_emoji = is_pictograph(c) || c == '\u{fe0f}' && is_pictograph(before.0);
        before = (c, ends_emoji);
        Some((at, c, is_invisible(c) && !is_of_emoji && c != '\t'))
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

/// The text up to its first `max` characters, with an ellipsis when that isn't all.
pub fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{cut, is_invisible, visible, visible_lines};

    #[test]
    fn a_text_is_cut_between_characters() {
        assert_eq!([cut("añb", 3), cut("añb", 2), cut("", 0)], ["añb", "añ…", ""]);
    }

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
            ("日\u{200d}本\u{fe0f}", "日\\u{200d}本\\u{fe0f}"),
            (
                "❤\u{fe0f}\u{200d}🔥 1\u{fe0f}\u{20e3} ©\u{fe0f}",
                "❤\u{fe0f}\u{200d}🔥 1\u{fe0f}\u{20e3} ©\u{fe0f}",
            ),
            ("1\u{fe0f}2 ❤\u{fe0f}\u{fe0f}\u{fe0e}", "1\\u{fe0f}2 ❤\u{fe0f}\\u{fe0f}\\u{fe0e}"),
            ("🔥\u{200d}\u{200d}🔥\u{200d}", "🔥\\u{200d}\\u{200d}🔥\\u{200d}"),
        ] {
            assert_eq!(&*visible(text), expected);
        }
    }

    #[test]
    fn whatever_unicode_leaves_out_of_sight_is_invisible() {
        // `Default_Ignorable_Code_Point` of Unicode 17, whole.
        const IGNORABLE: [(u32, u32); 17] = [
            (0xad, 0xad),
            (0x34f, 0x34f),
            (0x61c, 0x61c),
            (0x115f, 0x1160),
            (0x17b4, 0x17b5),
            (0x180b, 0x180f),
            (0x200b, 0x200f),
            (0x202a, 0x202e),
            (0x2060, 0x206f),
            (0x3164, 0x3164),
            (0xfe00, 0xfe0f),
            (0xfeff, 0xfeff),
            (0xffa0, 0xffa0),
            (0xfff0, 0xfff8),
            (0x1bca0, 0x1bca3),
            (0x1d173, 0x1d17a),
            (0xe0000, 0xe0fff),
        ];
        // Breaks of lines, and marks of annotations.
        const OTHERS: [(u32, u32); 2] = [(0x2028, 0x2029), (0xfff9, 0xfffb)];
        for c in '\0'..=char::MAX {
            let is_in = |ranges: &[(u32, u32)]| ranges.iter().any(|(a, b)| (*a..=*b).contains(&u32::from(c)));
            assert_eq!(is_invisible(c), c.is_control() || is_in(&IGNORABLE) || is_in(&OTHERS), "{c:?}");
        }
    }
}
