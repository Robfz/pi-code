//! pi's own tools: `read`, `bash`, `grep`, `find` and `ls`. `file_edits` has `edit` and `write`.

use gpui_kit::assets::IconName;
use serde_json::Value;

use super::{Target, ToolCall, ToolLabel, ToolRenderer, plural, truncate};

pub struct Read;

impl ToolRenderer for Read {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        ToolLabel::new(IconName::FileText, call.verb("Reading", "Read", "Read failed"))
            .target(call.path().map(|path| Target::Path(path.to_owned())))
            .meta(read_range(&call.args))
    }
}

/// `:start-end`, unless the call reads the whole file.
fn read_range(args: &Value) -> Option<String> {
    let number = |key: &str| args.get(key).and_then(Value::as_i64);
    let start = number("offset").unwrap_or(1);
    match number("limit") {
        Some(limit) => Some(format!(":{start}-{}", start + limit - 1)),
        None => (start > 1).then(|| format!(":{start}-")),
    }
}

pub struct Bash;

impl ToolRenderer for Bash {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let command = call.arg("command").map(split_cd);
        let exit_code = call.result.as_ref().filter(|_| call.has_failed());
        let exit_code = exit_code.and_then(|result| exit_code_in(&result.content.text()));
        ToolLabel::new(IconName::SquareTerminal, call.verb("Running", "Ran", "Command failed"))
            .target(command.map(|(dir, command)| Target::Code { text: truncate(command, 200), dir }))
            .meta(exit_code.map(|code| format!("exit {code}")))
    }

    fn opens_while_running(&self) -> bool {
        true
    }
}

/// pi ends a failed command's output with how it ended.
fn exit_code_in(output: &str) -> Option<u32> {
    let (_, code) = output.trim_end().rsplit_once("Command exited with code ")?;
    code.parse().ok().filter(|code| *code != 0)
}

/// A command without its leading `cd <dir> &&` (or `;`), after that folder.
fn split_cd(command: &str) -> (Option<String>, &str) {
    let split = || {
        let rest = command.trim_start().strip_prefix("cd")?;
        let rest = rest.strip_prefix(char::is_whitespace)?.trim_start();
        let (dir, rest) = shell_word(rest)?;
        let rest = rest.trim_start();
        let command = rest.strip_prefix("&&").or_else(|| rest.strip_prefix(';'))?.trim_start();
        (!command.is_empty()).then_some((dir, command))
    };
    split().map_or((None, command), |(dir, command)| (Some(dir), command))
}

/// The first word, without its quotes or backslashes, and what follows it.
fn shell_word(text: &str) -> Option<(String, &str)> {
    if let Some(quote) = text.chars().next().filter(|c| ['"', '\''].contains(c)) {
        let (word, rest) = text[1..].split_once(quote)?;
        return Some((word.to_owned(), rest));
    }
    let mut word = String::new();
    let mut chars = text.char_indices();
    let end = loop {
        match chars.next() {
            None => break text.len(),
            Some((_, '\\')) => word.push(chars.next()?.1),
            Some((at, c)) if c.is_whitespace() || "\"';&|".contains(c) => break at,
            Some((_, c)) => word.push(c),
        }
    };
    (!word.is_empty()).then(|| (word, &text[end..]))
}

/// `grep` and `find`.
pub struct Search;

impl ToolRenderer for Search {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let pattern = call.arg("pattern");
        let items = result_count(call);
        let meta = |one, many| items.map(|count| format!("· {}", plural(count, one, many)));
        if &*call.name == "grep" {
            ToolLabel::new(IconName::TextSearch, call.verb("Searching", "Searched", "Search failed"))
                .target(pattern.map(|pattern| Target::code(format!("/{pattern}/"))))
                .meta(meta("match", "matches"))
        } else {
            ToolLabel::new(IconName::FileSearch, call.verb("Finding", "Found", "Find failed"))
                .target(pattern.map(Target::code))
                .meta(meta("file", "files"))
        }
    }
}

pub struct List;

impl ToolRenderer for List {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        let count = result_count(call).map(|count| format!("· {}", plural(count, "entry", "entries")));
        ToolLabel::new(IconName::FolderOpen, call.verb("Listing", "Listed", "List failed"))
            .target(Some(Target::Path(call.path().unwrap_or(".").to_owned())))
            .meta(count)
    }
}

/// How many results a search or listing has: of `grep`'s lines, those that match rather than give
/// context. None until it is done.
fn result_count(call: &ToolCall) -> Option<usize> {
    const NONE: [&str; 3] = ["No matches found", "No files found matching pattern", "(empty directory)"];
    let output = call.output()?;
    let body = without_notice(&output).trim_end_matches('\n');
    if body.is_empty() || NONE.contains(&body.trim()) {
        return Some(0);
    }
    let matches = if &*call.name == "grep" { body.lines().filter(|line| is_match(line)).count() } else { 0 };
    Some(if matches > 0 { matches } else { body.lines().count() })
}

/// Whether a line of `grep` is `path:12: text`.
fn is_match(line: &str) -> bool {
    line.match_indices(':').any(|(at, _)| {
        let digits = line[at + 1..].bytes().take_while(u8::is_ascii_digit).count();
        at > 0 && digits > 0 && line[at + 1 + digits..].starts_with(": ")
    })
}

/// The output without what pi says after it: `[Showing lines 1-50 of 200. …]`.
fn without_notice(output: &str) -> &str {
    match output.rsplit_once("\n\n[") {
        Some((body, notice)) if notice.trim_end().ends_with(']') && !notice.trim_end().contains('\n') => body,
        _ => output,
    }
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Failed, Running, Streaming};
    use serde_json::json;

    use super::super::testing::{call, line, with_result};
    use super::*;

    #[test]
    fn verbs_follow_the_status() {
        let args = json!({ "path": "a.ts", "command": "ls", "pattern": "x" });
        for (name, running, done, failed) in [
            ("read", "Reading a.ts", "Read a.ts", "Read failed a.ts"),
            ("bash", "Running ls", "Ran ls", "Command failed ls"),
            ("grep", "Searching /x/", "Searched /x/", "Search failed /x/"),
            ("find", "Finding x", "Found x", "Find failed x"),
            ("ls", "Listing a.ts", "Listed a.ts", "List failed a.ts"),
        ] {
            for (status, expected) in
                [(Streaming, running), (Running, running), (Done, done), (Failed, failed)]
            {
                assert_eq!(line(&call(name, args.clone(), status)), expected);
            }
        }
    }

    #[test]
    fn the_meta_says_what_came_out() {
        let done = |name: &str, args: Value, text: &str| {
            line(&with_result(call(name, args, Done), text, Value::Null))
        };
        let grep = |text: &str| done("grep", json!({ "pattern": "a" }), text);
        assert_eq!(grep("x:1: a\nx-2- b\nx:3: a"), "Searched /a/ · 2 matches");
        assert_eq!(grep("No matches found"), "Searched /a/ · 0 matches");
        assert_eq!(done("find", json!({ "pattern": "*.ts" }), "a.ts\n"), "Found *.ts · 1 file");
        assert_eq!(done("ls", json!({}), "a\nb\n\n[2 entries limit reached]"), "Listed . · 2 entries");
        let failed = call("bash", json!({ "command": "x" }), Failed);
        let failed = with_result(failed, "no\n\nCommand exited with code 3", Value::Null);
        assert_eq!(line(&failed), "Command failed x exit 3");
        assert_eq!(failed.error().as_deref(), Some("no"));
    }

    #[test]
    fn a_read_names_its_lines() {
        let read = |args: Value| line(&call("read", args, Done));
        assert_eq!(read(json!({ "path": "a", "offset": 5, "limit": 10 })), "Read a :5-14");
        assert_eq!(read(json!({ "path": "a", "limit": 10 })), "Read a :1-10");
        assert_eq!(read(json!({ "path": "a", "offset": 5 })), "Read a :5-");
        assert_eq!(read(json!({ "file_path": "a", "offset": 1 })), "Read a");
    }

    #[test]
    fn a_leading_cd_is_split_off() {
        for (command, dir, rest) in [
            ("cd /repo && pnpm test", "/repo", "pnpm test"),
            ("  cd 'my dir';ls", "my dir", "ls"),
            (r"cd my\ dir && ls", "my dir", "ls"),
            ("cd \"a b\" && ls", "a b", "ls"),
        ] {
            assert_eq!(split_cd(command), (Some(dir.to_owned()), rest));
        }
        for command in ["cd /repo", "cd /repo && ", "cdx a && b", "cd a | b", "ls && cd a", "cd 'a && b"] {
            assert_eq!(split_cd(command), (None, command));
        }
    }

    #[test]
    fn exit_codes_are_read_from_the_end() {
        assert_eq!(exit_code_in("boom\n\nCommand exited with code 2\n"), Some(2));
        assert_eq!(exit_code_in("Command exited with code 2\nmore"), None);
        assert_eq!(exit_code_in("Command aborted"), None);
    }

    #[test]
    fn notices_and_context_are_not_results() {
        assert_eq!(without_notice("a\nb\n\n[100 matches limit reached]"), "a\nb");
        assert_eq!(without_notice("a\n\n[x]\nb"), "a\n\n[x]\nb");
        assert!(is_match("src/a.ts:12: let a") && is_match("C:a:1: b"));
        assert!(!is_match("src/a.ts-12- let a") && !is_match("a: 1: b"));
    }
}
