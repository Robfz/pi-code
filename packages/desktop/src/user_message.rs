//! What a prompt's text holds besides what the user typed: a port of `packages/protocol`'s
//! `user-message.ts` and of the blocks it reads. Lengths in the blocks are in UTF-16 units.

use std::sync::Arc;

use crate::protocol::{Entry, EntryBody, Message};

const SKILL_CLOSE: &str = "\n</skill>";
const FILE_CLOSE: &str = "\n</file>";
const PR_CLOSE: &str = "\n</pr>";

/// A prompt's text without its leading blocks: an expanded skill, attached files, pull requests.
#[derive(Debug, Eq, PartialEq)]
pub struct UserMessage<'a> {
    /// The name of the expanded skill.
    pub skill: Option<&'a str>,
    /// `#12 Title` of the first pull request block.
    pub pr: Option<String>,
    pub body: &'a str,
}

impl<'a> UserMessage<'a> {
    pub fn split(text: &'a str) -> Self {
        let (skill, mut body) = split_skill(text).map_or((None, text), |(name, args)| (Some(name), args));
        while let Some(rest) = skip_file(body) {
            body = rest;
        }
        let mut pr = None;
        while let Some((label, rest)) = split_pr(body) {
            pr.get_or_insert(label);
            body = rest;
        }
        Self { skill, pr, body }
    }
}

/// The block an attached text file is sent as, ahead of the typed text.
pub fn format_file_block(name: &str, text: &str) -> String {
    let name = name.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('\n', "&#10;");
    let length = text.encode_utf16().count();
    format!("<file name=\"{name}\" length=\"{length}\">\n{text}\n</file>\n")
}

fn unescape(value: &str) -> String {
    value.replace("&#10;", "\n").replace("&lt;", "<").replace("&quot;", "\"").replace("&amp;", "&")
}

/// Splits the text after a block's header into its content's end and what follows the block. The
/// content ends at `length` when a closing line is there, else at the first closing line.
fn after_block<'a>(text: &'a str, length: Option<usize>, close: &str) -> Option<&'a str> {
    let closes_at = |at: usize| {
        let after = text.get(at..)?.strip_prefix(close)?;
        if after.is_empty() { Some(after) } else { after.strip_prefix('\n') }
    };
    let measured = length.and_then(|length| closes_at(utf16_offset(text, length)?));
    measured.or_else(|| text.match_indices(close).find_map(|(at, _)| closes_at(at)))
}

/// The byte offset of the UTF-16 offset `units`.
fn utf16_offset(text: &str, units: usize) -> Option<usize> {
    let mut left = units;
    for (at, char) in text.char_indices() {
        if left == 0 {
            return Some(at);
        }
        left = left.checked_sub(char.len_utf16())?;
    }
    (left == 0).then_some(text.len())
}

/// The name of a leading skill block, and its arguments. pi neither escapes its attributes nor
/// writes its length: it ends at the first closing line that ends the text or precedes the arguments.
fn split_skill(text: &str) -> Option<(&str, &str)> {
    let (name, rest) = text.strip_prefix("<skill name=\"")?.split_once('"')?;
    let (location, rest) = rest.strip_prefix(" location=\"")?.split_once('"')?;
    let content = rest.strip_prefix(">\n")?;
    if name.is_empty() || location.is_empty() {
        return None;
    }
    let args = content.match_indices(SKILL_CLOSE).find_map(|(at, close)| {
        let after = &content[at + close.len()..];
        if after.is_empty() { Some(after) } else { after.strip_prefix("\n\n").filter(|a| !a.is_empty()) }
    })?;
    Some((name, args))
}

/// The text after a leading file block.
fn skip_file(text: &str) -> Option<&str> {
    let (header, rest) = text.strip_prefix("<file name=\"")?.split_once('\n')?;
    let attributes = header.strip_suffix("\">")?;
    let length = attributes.rsplit_once("\" length=\"").and_then(|(_, length)| length.parse().ok());
    after_block(rest, length, FILE_CLOSE)
}

/// The label of a leading pull request block, and the text after it.
fn split_pr(text: &str) -> Option<(String, &str)> {
    let (header, rest) = text.strip_prefix("<pr number=\"")?.split_once('\n')?;
    let (number, header) = header.split_once("\" state=\"")?;
    let (state, header) = header.split_once("\" title=\"")?;
    let (title, header) = header.split_once("\" url=\"")?;
    let (_, header) = header.split_once('"')?;
    let (updated, header) = match header.strip_prefix(" update=\"true\"") {
        Some(header) => (" (updated)", header),
        None => ("", header),
    };
    let length = header.strip_prefix(" length=\"")?.strip_suffix("\">")?.parse().ok()?;
    let number: u64 = number.parse().ok()?;
    if !["open", "closed", "merged"].contains(&state) {
        return None;
    }
    let rest = after_block(rest, Some(length), PR_CLOSE)?;
    Some((format!("#{number} {}{updated}", unescape(title)), rest))
}

/// What the user typed on `branch`, newest first: prompts without their blocks (an expanded skill as
/// its command) and bash commands. Leaves out blank prompts, those led by pull request blocks, which
/// the user didn't type, and repeats of the one before.
pub fn prompt_history(branch: &[&Arc<Entry>]) -> Vec<String> {
    let mut history: Vec<String> = Vec::new();
    for entry in branch.iter().rev() {
        let typed = match &entry.body {
            EntryBody::Message { message: Message::User { content, .. } } => {
                let text = content.text();
                let message = UserMessage::split(&text);
                let body = message.body.trim();
                match message.skill {
                    _ if message.pr.is_some() => continue,
                    Some(skill) => format!("/skill:{skill} {body}").trim_end().to_owned(),
                    None => body.to_owned(),
                }
            }
            EntryBody::Message { message: Message::BashExecution(bash) } => {
                format!("{}{}", if bash.exclude_from_context { "!!" } else { "!" }, bash.command)
            }
            _ => continue,
        };
        if !typed.is_empty() && history.last() != Some(&typed) {
            history.push(typed);
        }
    }
    history
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const SKILL: &str = "<skill name=\"review\" location=\"/s/SKILL.md\">\nSteps\n</skill>";
    const PR: &str = "<pr number=\"12\" state=\"open\" title=\"Fix &quot;a&quot; &amp; &lt;b>\" url=\"u\" length=\"3\">\nx\ny\n</pr>\n";

    fn split(text: &str) -> (Option<&str>, Option<String>, &str) {
        let UserMessage { skill, pr, body } = UserMessage::split(text);
        (skill, pr, body)
    }

    #[test]
    fn file_blocks_round_trip() {
        assert_eq!(
            format_file_block("a&\"<\n.ts", "é😀"),
            "<file name=\"a&amp;&quot;&lt;&#10;.ts\" length=\"3\">\né😀\n</file>\n"
        );
        let files = [("a.ts", "const a = 1;\n"), ("b.md", ""), ("c.xml", "😀1\n</file>\n2")];
        let blocks: String = files.iter().map(|(name, text)| format_file_block(name, text)).collect();
        assert_eq!(split(&format!("{blocks}explain")), (None, None, "explain"));
    }

    #[test]
    fn a_file_block_without_a_right_length_ends_at_its_first_closing_line() {
        for header in ["<file name=\"a\">", "<file name=\"a\" length=\"99\">"] {
            let text = format!("{header}\n1\n</file>\n2\n</file>\n");
            assert_eq!(split(&text).2, "2\n</file>\n");
        }
        for text in
            ["<file name=\"a\">\nx\n", "<file name=\"a\">\nx\n</file>trailing", "see <file name=\"a\">"]
        {
            assert_eq!(split(text), (None, None, text));
        }
    }

    #[test]
    fn a_skill_comes_before_files_and_pull_requests() {
        let text = format!("{SKILL}\n\n{}{PR}Read it", format_file_block("a.ts", "x"));
        assert_eq!(split(&text), (Some("review"), Some("#12 Fix \"a\" & <b>".into()), "Read it"));
        assert_eq!(split(SKILL), (Some("review"), None, ""));
        let unfinished = format!("{SKILL}\nargs");
        assert_eq!(split(&unfinished), (None, None, unfinished.as_str()));
        let updated = PR.replace(" length", " update=\"true\" length");
        assert_eq!(split(&updated).1.unwrap(), "#12 Fix \"a\" & <b> (updated)");
        let draft = PR.replace("open", "draft");
        assert_eq!(split(&draft), (None, None, draft.as_str()));
    }

    fn history(messages: &[Value]) -> Vec<String> {
        let entries: Vec<Arc<Entry>> = messages
            .iter()
            .map(|message| {
                serde_json::from_value(json!({ "id": "e", "type": "message", "message": message })).unwrap()
            })
            .collect();
        prompt_history(&entries.iter().collect::<Vec<_>>())
    }

    fn user(content: impl Into<Value>) -> Value {
        json!({ "role": "user", "content": content.into() })
    }

    #[test]
    fn history_is_what_the_user_typed_newest_first() {
        let file = format_file_block("a.ts", "x");
        let image = json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" });
        let messages = [
            user(format!("{file}review this\n")),
            json!({ "role": "assistant", "content": [{ "type": "text", "text": "ok" }] }),
            json!({ "role": "bashExecution", "command": "ls", "output": "", "exitCode": 0 }),
            json!({ "role": "bashExecution", "command": "pwd", "excludeFromContext": true }),
            user(json!([{ "type": "text", "text": "one" }, image, { "type": "text", "text": "two" }])),
            user(format!("{PR}Give me an overview")),
            user(SKILL),
            user(format!("{SKILL}\n\n{file}check a.ts")),
        ];
        let expected =
            ["/skill:review check a.ts", "/skill:review", "one\ntwo", "!!pwd", "!ls", "review this"];
        assert_eq!(history(&messages), expected);
    }

    #[test]
    fn history_skips_blank_prompts_and_repeats() {
        let file = format_file_block("a.ts", "x");
        let messages =
            [user("again"), user("once"), user("again"), user(" "), user("  again \n"), user(file)];
        assert_eq!(history(&messages), ["again", "once", "again"]);
    }
}
