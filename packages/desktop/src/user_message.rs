//! What a prompt's text holds besides what the user typed: a port of `packages/protocol`'s
//! `user-message.ts` and of the blocks it reads. Lengths in the blocks are in UTF-16 units.

use std::sync::Arc;

use crate::protocol::{Entry, EntryBody, Message};

const SKILL_CLOSE: &str = "\n</skill>";
const FILE_CLOSE: &str = "\n</file>";
const PR_CLOSE: &str = "\n</pr>";

/// A prompt's text, split into its leading blocks and what was typed.
#[derive(Debug, Eq, PartialEq)]
pub struct UserMessage<'a> {
    pub skill: Option<Skill<'a>>,
    pub files: Vec<File<'a>>,
    pub prs: Vec<PullRequest<'a>>,
    pub body: &'a str,
}

/// An expanded `/skill:name` command.
#[derive(Debug, Eq, PartialEq)]
pub struct Skill<'a> {
    pub name: &'a str,
    pub content: &'a str,
}

/// An attached text file.
#[derive(Debug, Eq, PartialEq)]
pub struct File<'a> {
    /// Often its path.
    pub name: String,
    pub text: &'a str,
}

/// The context of a pull request.
#[derive(Debug, Eq, PartialEq)]
pub struct PullRequest<'a> {
    pub number: u64,
    pub title: String,
    /// `open`, `closed` or `merged`.
    pub state: &'a str,
    /// Whether it brings one given before up to date.
    pub update: bool,
    pub text: &'a str,
}

impl PullRequest<'_> {
    /// `#12 Title`.
    pub fn label(&self) -> String {
        format!("#{} {}{}", self.number, self.title, if self.update { " (updated)" } else { "" })
    }
}

impl<'a> UserMessage<'a> {
    pub fn split(text: &'a str) -> Self {
        let (skill, mut body) = split_skill(text).map_or((None, text), |(skill, args)| (Some(skill), args));
        let (mut files, mut prs) = (Vec::new(), Vec::new());
        while let Some((file, rest)) = split_file(body) {
            files.push(file);
            body = rest;
        }
        while let Some((pr, rest)) = split_pr(body) {
            prs.push(pr);
            body = rest;
        }
        Self { skill, files, prs, body }
    }
}

/// `text` in pieces of about `size` bytes, each ending with a line where one ends in its second half.
/// The line break between two pieces is in neither.
pub fn pieces(text: &str, size: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while rest.len() > size {
        let most = rest.floor_char_boundary(size);
        let line = rest.as_bytes()[most / 2..most].iter().rposition(|byte| *byte == b'\n');
        let end = line.map_or(most, |line| most / 2 + line);
        pieces.push(&rest[..end]);
        rest = &rest[end + usize::from(line.is_some())..];
    }
    pieces.push(rest);
    pieces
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

/// Splits the text after a block's header into its content and what follows the block. The content ends
/// at `length` when a closing line is there, else at the first closing line.
fn split_block<'a>(text: &'a str, length: Option<usize>, close: &str) -> Option<(&'a str, &'a str)> {
    let closes_at = |at: usize| {
        let after = text.get(at..)?.strip_prefix(close)?;
        let after = if after.is_empty() { after } else { after.strip_prefix('\n')? };
        Some((&text[..at], after))
    };
    let measured = length.and_then(|length| closes_at(utf16_offset(text, length)?));
    measured.or_else(|| text.match_indices(close).find_map(|(at, _)| closes_at(at)))
}

/// The byte offset of the UTF-16 offset `units`.
fn utf16_offset(text: &str, units: usize) -> Option<usize> {
    if text.as_bytes().get(..units)?.is_ascii() {
        return Some(units);
    }
    let mut left = units;
    for (at, char) in text.char_indices() {
        if left == 0 {
            return Some(at);
        }
        left = left.checked_sub(char.len_utf16())?;
    }
    (left == 0).then_some(text.len())
}

/// A leading skill block, and its arguments. pi neither escapes its attributes nor writes its length: it
/// ends at the first closing line that ends the text or precedes the arguments.
fn split_skill(text: &str) -> Option<(Skill<'_>, &str)> {
    let (name, rest) = text.strip_prefix("<skill name=\"")?.split_once('"')?;
    let (location, rest) = rest.strip_prefix(" location=\"")?.split_once('"')?;
    let content = rest.strip_prefix(">\n")?;
    if name.is_empty() || location.is_empty() {
        return None;
    }
    let (end, args) = content.match_indices(SKILL_CLOSE).find_map(|(at, close)| {
        let after = &content[at + close.len()..];
        let args = if after.is_empty() { Some(after) } else { after.strip_prefix("\n\n") };
        Some((at, args.filter(|args| after.is_empty() || !args.is_empty())?))
    })?;
    Some((Skill { name, content: &content[..end] }, args))
}

/// A leading file block, and the text after it.
fn split_file(text: &str) -> Option<(File<'_>, &str)> {
    let (header, rest) = text.strip_prefix("<file name=\"")?.split_once('\n')?;
    let attributes = header.strip_suffix("\">")?;
    let measured = attributes.rsplit_once("\" length=\"");
    let measured = measured.and_then(|(name, length)| Some((name, length.parse().ok()?)));
    let (name, length) = measured.map_or((attributes, None), |(name, length)| (name, Some(length)));
    let (text, rest) = split_block(rest, length, FILE_CLOSE)?;
    Some((File { name: unescape(name), text }, rest))
}

/// A leading pull request block, and the text after it.
fn split_pr(text: &str) -> Option<(PullRequest<'_>, &str)> {
    let (header, rest) = text.strip_prefix("<pr number=\"")?.split_once('\n')?;
    let (number, header) = header.split_once("\" state=\"")?;
    let (state, header) = header.split_once("\" title=\"")?;
    let (title, header) = header.split_once("\" url=\"")?;
    let (_, header) = header.split_once('"')?;
    let updated = header.strip_prefix(" update=\"true\"");
    let length = updated.unwrap_or(header).strip_prefix(" length=\"")?.strip_suffix("\">")?.parse().ok()?;
    if !["open", "closed", "merged"].contains(&state) {
        return None;
    }
    let (text, rest) = split_block(rest, Some(length), PR_CLOSE)?;
    let title = unescape(title);
    Some((PullRequest { number: number.parse().ok()?, title, state, update: updated.is_some(), text }, rest))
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
                    _ if !message.prs.is_empty() => continue,
                    Some(skill) => format!("/skill:{} {body}", skill.name).trim_end().to_owned(),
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
        let UserMessage { skill, prs, body, .. } = UserMessage::split(text);
        (skill.map(|skill| skill.name), prs.first().map(PullRequest::label), body)
    }

    #[test]
    fn file_blocks_round_trip() {
        assert_eq!(
            format_file_block("a&\"<\n.ts", "é😀"),
            "<file name=\"a&amp;&quot;&lt;&#10;.ts\" length=\"3\">\né😀\n</file>\n"
        );
        let files = [("a.ts", "const a = 1;\n"), ("b.md", ""), ("c.xml", "😀1\n</file>\n2")];
        let blocks: String = files.iter().map(|(name, text)| format_file_block(name, text)).collect();
        let text = format!("{blocks}explain");
        let message = UserMessage::split(&text);
        assert_eq!(message.body, "explain");
        let read: Vec<_> = message.files.iter().map(|file| (&*file.name, file.text)).collect();
        assert_eq!(read, files);
    }

    #[test]
    fn a_block_has_all_that_was_in_it() {
        let text = format!("{SKILL}\n\n{PR}{}", PR.replace("open", "merged"));
        let message = UserMessage::split(&text);
        assert_eq!(message.skill, Some(Skill { name: "review", content: "Steps" }));
        let states: Vec<_> = message.prs.iter().map(|pr| (pr.number, pr.state, pr.update, pr.text)).collect();
        assert_eq!(states, [(12, "open", false, "x\ny"), (12, "merged", false, "x\ny")]);
        // Out of their order, blocks are text.
        let text = format!("{PR}{}hi", format_file_block("a.ts", "x"));
        let message = UserMessage::split(&text);
        assert_eq!((message.files.len(), message.body), (0, &text[PR.len()..]));
        // A closing line that isn't followed by the arguments is part of the skill.
        let skill = "<skill name=\"x\" location=\"/x\">\na\n</skill>\nb\n</skill>\n\nargs";
        let message = UserMessage::split(skill);
        assert_eq!((message.skill.unwrap().content, message.body), ("a\n</skill>\nb", "args"));
    }

    #[test]
    fn a_text_is_cut_between_lines() {
        assert_eq!(pieces("", 4), [""]);
        assert_eq!(pieces("abcd", 4), ["abcd"]);
        assert_eq!(pieces("ab\ncd\nef\n", 6), ["ab\ncd", "ef\n"]);
        // Without a line break, or with one too early to be worth it.
        assert_eq!(pieces("ééé", 3), ["é", "é", "é"]);
        assert_eq!(pieces("a\nbcdefgh", 6), ["a\nbcde", "fgh"]);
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
