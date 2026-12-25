//! Decoding of what the server sends.

use serde::de::DeserializeOwned;

/// Decodes `json`. A text that pi cut inside a surrogate pair holds half of it as an escape, which is
/// valid to JavaScript but not to serde: it is replaced in `json` by U+FFFD, whose escape is as long.
pub fn decode<T: DeserializeOwned>(json: &mut [u8]) -> serde_json::Result<T> {
    replace_unpaired_surrogates(json);
    serde_json::from_slice(json)
}

/// What was wrong with the JSON and where. The error's own message can quote the text.
pub fn describe(error: &serde_json::Error) -> String {
    format!("{:?} error at line {} column {}", error.classify(), error.line(), error.column())
}

/// The UTF-16 unit of the `\uXXXX` that `json` starts with.
fn unicode_escape(json: &[u8]) -> Option<u16> {
    let digits = json.strip_prefix(b"\\u")?.get(..4)?;
    u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}

fn replace_unpaired_surrogates(json: &mut [u8]) {
    const ESCAPE: usize = r"\uXXXX".len();
    let mut at = 0;
    while let Some(offset) = json.get(at..).and_then(|rest| rest.iter().position(|byte| *byte == b'\\')) {
        at += offset;
        at += match unicode_escape(&json[at..]) {
            Some(0xd800..=0xdbff)
                if matches!(unicode_escape(&json[at + ESCAPE..]), Some(0xdc00..=0xdfff)) =>
            {
                2 * ESCAPE
            }
            Some(0xd800..=0xdfff) => {
                json[at..at + ESCAPE].copy_from_slice(br"\ufffd");
                ESCAPE
            }
            // Also past the second backslash of an escaped one.
            _ => 2,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decoded(json: &str) -> String {
        decode(&mut json.as_bytes().to_vec()).unwrap()
    }

    #[test]
    fn halves_of_surrogate_pairs_are_replaced() {
        for (json, expected) in [
            (r#""a\ud83d""#, "a\u{fffd}"),
            (r#""\ude00b""#, "\u{fffd}b"),
            (r#""\uD83D\uD83D\uDE00""#, "\u{fffd}😀"),
            (r#""\ud83d\n\u00e9""#, "\u{fffd}\né"),
            (r#""\ud83dude00""#, "\u{fffd}ude00"),
        ] {
            assert_eq!(decoded(json), expected, "{json}");
        }
    }

    #[test]
    fn valid_escapes_are_kept() {
        for (json, expected) in [
            (r#""\ud83d\ude00 é""#, "😀 é"),
            // A backslash and the text `ud83d`.
            (r#""\\ud83d""#, r"\ud83d"),
            (r#""\\\\ud83d\\""#, r"\\ud83d\"),
            (r#""\"\u00e9\/""#, "\"é/"),
        ] {
            assert_eq!(decoded(json), expected, "{json}");
        }
    }

    #[test]
    fn what_is_cut_short_is_an_error() {
        for json in [r#""\"#, r#""\u"#, r#""\ud83"#, r#""\ud83d"#, r#""\ud83d\u"#, r#""\uzzzz""#] {
            assert!(decode::<String>(&mut json.as_bytes().to_vec()).is_err(), "{json}");
        }
    }
}
