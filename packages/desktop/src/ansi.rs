//! ANSI escapes in the output of commands and the texts of extensions.

use std::borrow::Cow;

const ESC: char = '\u{1b}';
const BEL: char = '\u{7}';

/// Removes ANSI escape sequences: CSI (colours, cursor moves), OSC (links, titles) and lone
/// two-character ones. A sequence cut short stays, as in the web client's `stripAnsi`.
pub fn strip_ansi(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(ESC) {
        plain.push_str(&rest[..start]);
        rest = &rest[start..];
        let length = sequence_length(&rest[1..]).map_or_else(
            || {
                plain.push(ESC);
                1
            },
            |length| 1 + length,
        );
        rest = &rest[length..];
    }
    plain + rest
}

/// Output as a terminal shows it: without escapes, and of a line written over itself, the last version.
pub fn terminal_text(output: &str) -> Cow<'_, str> {
    let output = output.trim_end_matches(['\n', '\r']);
    if !output.contains([ESC, '\r']) {
        return Cow::Borrowed(output);
    }
    let output = strip_ansi(output);
    let lines =
        output.split('\n').map(|line| line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default());
    Cow::Owned(lines.collect::<Vec<_>>().join("\n"))
}

/// Output that isn't written to a terminal, without escapes: all of it, with any line break as one.
pub fn plain_text(output: &str) -> Cow<'_, str> {
    let output = output.trim_end_matches(['\n', '\r']);
    if !output.contains([ESC, '\r']) {
        return Cow::Borrowed(output);
    }
    Cow::Owned(strip_ansi(output).replace("\r\n", "\n").replace('\r', "\n"))
}

/// The length of the escape sequence whose ESC precedes `text`, if it is complete.
fn sequence_length(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let csi = || {
        let parameters = bytes[1..].iter().take_while(|b| (b'0'..=b'?').contains(b)).count();
        let intermediates = bytes[1 + parameters..].iter().take_while(|b| (b' '..=b'/').contains(b)).count();
        let end = 1 + parameters + intermediates;
        bytes.get(end).filter(|b| (b'@'..=b'~').contains(b)).map(|_| end + 1)
    };
    let osc = || {
        let end = text.find([ESC, BEL])?;
        if text[end..].starts_with(BEL) {
            return Some(end + 1);
        }
        text[end + 1..].starts_with('\\').then_some(end + 2)
    };
    match bytes.first()? {
        b'[' => csi(),
        b']' => osc(),
        b'@'..=b'Z' | b'\\'..=b'_' => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{plain_text, strip_ansi, terminal_text};

    #[test]
    fn strips_escape_sequences() {
        assert_eq!(strip_ansi("\u{1b}[38;2;138;190;183m🔌 MCP: 2 servers\u{1b}[39m"), "🔌 MCP: 2 servers");
        assert_eq!(strip_ansi("\u{1b}]8;;https://a.b\u{1b}\\link\u{1b}]8;;\u{7}!"), "link!");
        assert_eq!(strip_ansi("a\u{1b}Mb\u{1b}[?25l"), "ab");
        assert_eq!(strip_ansi("cut \u{1b}[38;2"), "cut \u{1b}[38;2");
    }

    #[test]
    fn output_is_what_a_terminal_would_show() {
        assert_eq!(terminal_text("a\nb\n\n"), "a\nb");
        assert_eq!(terminal_text("\u{1b}[31mred\u{1b}[0m\r\n10%\r55%\r100%\r\nend\n"), "red\n100%\nend");
    }

    #[test]
    fn output_of_no_terminal_is_whole() {
        assert_eq!(plain_text("a\nb\n\n"), "a\nb");
        assert_eq!(plain_text("\u{1b}[31ma.csv\u{1b}[0m:1: x\ry\r\nend\r"), "a.csv:1: x\ny\nend");
    }
}
