//! pi's own tools: `read`, `bash`, `grep`, `find` and `ls`. `file_edits` has `edit` and `write`.

use gpui_kit::assets::IconName;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use serde_json::Value;

use super::parts::{MAX_IMAGE, failure, note, output};
use super::{Body, Target, ToolCall, ToolLabel, ToolRenderer, plural, truncate};
use crate::ansi::{plain_text, terminal_text};
use crate::views::images::images;
use crate::views::lines::Lines;
use crate::views::look::{INSET, Look, MICRO};
use crate::views::{ScrollBox, body_card, selectable};

/// The tallest that the code of a file is.
const MAX_CODE: Pixels = px(384.);

pub struct Read;

impl ToolRenderer for Read {
    fn label(&self, call: &ToolCall) -> ToolLabel {
        ToolLabel::new(IconName::FileText, call.verb("Reading", "Read", "Read failed"))
            .target(call.path().map(|path| Target::Path(path.to_owned())))
            .meta(read_range(&call.args))
    }

    fn body(&self, call: &ToolCall, body: &Body, window: &mut Window, cx: &mut App) -> AnyElement {
        let Some(result) = &call.result else { return note_body("Reading…", cx) };
        if call.has_failed() {
            return error(call, body, cx);
        }
        let images = images(body, &result.content, MAX_IMAGE, window, cx);
        let text = result.text();
        let (code, notice) = split_notice(&text);
        if code.is_empty() || images.is_some() {
            // The text beside an image is what pi says of it.
            let said = if images.is_some() { code.trim() } else { "Empty file" };
            let notes = Some(said).filter(|said| !said.is_empty()).into_iter().chain(notice);
            let notes = notes.map(|text| note(text.to_owned(), cx));
            let parts = v_flex().gap_2().children(images).children(notes.collect::<Vec<_>>());
            return body_card(cx).child(parts).into_any_element();
        }
        let lines = body.keep("code", cx, |_| {
            let first = number(&call.args, "offset").unwrap_or(1).max(1);
            let code = code.strip_suffix('\n').unwrap_or(code).replace("\r\n", "\n");
            Lines::code(code, first as usize, call.path().unwrap_or_default())
        });
        let look = Look::of(cx);
        let copy = {
            let lines = lines.clone();
            Clipboard::new(body.id("copy"))
                .accessibility_label("Copy code")
                .value_fn(move |_, _| lines.text().clone())
        };
        let rule = |part: Div| part.px(INSET).border_color(look.hairline);
        let code = look.mono(div()).py_3().text_color(look.subtle).child(ScrollBox::new(
            body.id("scroll"),
            MAX_CODE,
            lines.view(body.id("code"), None),
        ));
        body_card(cx)
            .p_0()
            .child(
                div().group("code").relative().child(code).child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .right(INSET)
                        .opacity(0.)
                        .group_hover("code", |copy| copy.opacity(1.))
                        .child(copy),
                ),
            )
            .children(notice.map(|notice| rule(div()).py_2().border_t_1().child(note(notice.to_owned(), cx))))
            .into_any_element()
    }
}

fn number(args: &Value, key: &str) -> Option<i64> {
    args.get(key)?.as_i64()
}

/// `:start-end`, unless the call reads the whole file.
fn read_range(args: &Value) -> Option<String> {
    let number = |key| number(args, key);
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
        let exit_code = exit_code.and_then(|result| match outcome(&result.text()).0 {
            Some(Outcome::Exit(code)) if code != 0 => Some(format!("exit {code}")),
            _ => None,
        });
        ToolLabel::new(IconName::SquareTerminal, call.verb("Running", "Ran", "Command failed"))
            .target(command.map(|(dir, command)| Target::Code { text: truncate(command, 200), dir }))
            .meta(exit_code)
    }

    fn opens_while_running(&self) -> bool {
        true
    }

    /// One surface: the command, its output, and how it ended.
    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        let is_live = call.result.is_none();
        let result = call.result.as_ref().or(call.partial.as_ref());
        let text = result.map(|result| result.text()).unwrap_or_default();
        let (outcome, output) = match call.has_failed() {
            true => outcome(&text),
            false => ((!is_live).then_some(Outcome::Exit(0)), &*text),
        };
        let look = Look::of(cx);
        let command = body.keep("command", cx, |_| {
            Lines::prompted("$", call.arg("command").unwrap_or_default().trim_end())
        });
        let command = div().text_color(look.foreground).child(command.view(body.id("command"), None));
        let is_error = call.has_failed() && outcome.is_none();
        let waiting = if is_live { "Waiting for output…" } else { "No output" };
        let output = self::output(body, "output", output, terminal_text, is_live, is_error, cx)
            .unwrap_or_else(|| div().text_color(look.faint).child(waiting).into_any_element());

        let has_failed = !matches!(outcome, None | Some(Outcome::Exit(0)));
        let timeout = number(&call.args, "timeout").map(|seconds| format!("timeout {seconds}s"));
        let end = [outcome.map(Outcome::text), timeout];
        let end = end.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let end = (!end.is_empty())
            .then(|| div().text_color(if has_failed { look.error_text } else { look.faint }).child(end));

        let details = call.result.as_ref().and_then(|result| result.details());
        let is_cut = details.and_then(|details| details.pointer("/truncation/truncated")?.as_bool());
        let cut = is_cut.filter(|is_cut| *is_cut).map(|_| {
            let path = details.and_then(|details| details.get("fullOutputPath")?.as_str());
            let path = path.map(|path| format!(" · full output in {path}")).unwrap_or_default();
            let text = format!("Output truncated{path}").into();
            // For its path.
            selectable(&body.id("cut"), &text).text_size(MICRO).text_color(look.muted)
        });
        let surface = look.mono(v_flex()).gap_1p5().child(command).child(output).children(end).children(cut);
        body_card(cx).child(surface).into_any_element()
    }
}

/// How a command ended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Exit(u32),
    Aborted,
    TimedOut(u32),
}

impl Outcome {
    fn text(self) -> String {
        match self {
            Self::Exit(code) => format!("exit {code}"),
            Self::Aborted => "aborted".to_owned(),
            Self::TimedOut(seconds) => format!("timed out after {seconds}s"),
        }
    }
}

/// How a failed command ended, which pi says after its output, and the output without it.
fn outcome(text: &str) -> (Option<Outcome>, &str) {
    let find = || {
        // On a line of its own: the output can be long, and is asked about at every frame.
        let text = text.trim_end();
        let (output, line) = text.split_at(text.rfind('\n').map_or(0, |at| at + 1));
        let end = line.strip_prefix("Command ")?;
        let outcome = if end == "aborted" {
            Outcome::Aborted
        } else if let Some(code) = end.strip_prefix("exited with code ") {
            Outcome::Exit(code.parse().ok()?)
        } else {
            let seconds = end.strip_prefix("timed out after ")?.trim_end_matches('s');
            Outcome::TimedOut(seconds.strip_suffix(" second")?.parse().ok()?)
        };
        Some((outcome, output.trim_end_matches('\n')))
    };
    find().map_or((None, text), |(outcome, output)| (Some(outcome), output))
}

/// The body of a call that has nothing to show but a word about it.
pub fn note_body(text: impl Into<SharedString>, cx: &App) -> AnyElement {
    body_card(cx).child(note(text, cx)).into_any_element()
}

/// The body of a failed call: its error.
pub fn error(call: &ToolCall, body: &Body, cx: &mut App) -> AnyElement {
    body_card(cx).child(failure(call, body, cx)).into_any_element()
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

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        results(call, body, cx)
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

    fn body(&self, call: &ToolCall, body: &Body, _: &mut Window, cx: &mut App) -> AnyElement {
        results(call, body, cx)
    }
}

/// What a search or listing found.
fn results(call: &ToolCall, body: &Body, cx: &mut App) -> AnyElement {
    let Some(result) = &call.result else { return note_body("Searching…", cx) };
    if call.has_failed() {
        return error(call, body, cx);
    }
    let text = result.text();
    let (found, notice) = split_notice(&text);
    let found =
        if is_nothing(found) { None } else { output(body, "output", found, plain_text, false, false, cx) };
    let found = found.unwrap_or_else(|| {
        let nothing = if text.trim().is_empty() { "No results" } else { text.trim() };
        note(nothing.to_owned(), cx).into_any_element()
    });
    let notice = notice.map(|notice| note(notice.to_owned(), cx));
    body_card(cx).child(v_flex().gap_2().child(found).children(notice)).into_any_element()
}

/// Whether the output of a search or listing says that there is nothing.
fn is_nothing(output: &str) -> bool {
    ["", "No matches found", "No files found matching pattern", "(empty directory)"].contains(&output.trim())
}

/// How many results a search or listing has: of `grep`'s lines, those that match rather than give
/// context. None until it is done.
fn result_count(call: &ToolCall) -> Option<usize> {
    let output = call.output()?;
    let count = || {
        let body = split_notice(&output).0.trim_end_matches('\n');
        if is_nothing(body) {
            return 0;
        }
        let is_grep = &*call.name == "grep";
        let matches = if is_grep { body.lines().filter(|line| is_match(line)).count() } else { 0 };
        if matches > 0 { matches } else { body.lines().count() }
    };
    Some(call.result.as_ref()?.counts(|| [count(), 0])[0])
}

/// Whether a line of `grep` is `path:12: text`.
fn is_match(line: &str) -> bool {
    line.match_indices(':').any(|(at, _)| {
        let digits = line[at + 1..].bytes().take_while(u8::is_ascii_digit).count();
        at > 0 && digits > 0 && line[at + 1 + digits..].starts_with(": ")
    })
}

/// Whether the text is what pi's tools say after what they return, rather than the last line of that.
fn is_notice(text: &str) -> bool {
    let after_number = text.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let of_number = [
        "more lines in file. Use offset=",
        "matches limit reached",
        "results limit reached",
        "entries limit reached",
    ];
    let is_limit = |rest: &str| {
        ["B", "KB", "MB"]
            .iter()
            .any(|unit| rest.strip_prefix(unit).is_some_and(|rest| rest.starts_with(" limit reached")))
    };
    let has_number = after_number.len() < text.len();
    has_number
        && after_number
            .strip_prefix(' ')
            .is_some_and(|rest| of_number.iter().any(|start| rest.starts_with(start)))
        || has_number && is_limit(after_number)
        || text.starts_with("Showing lines ") && text.contains("Use offset=")
        || text.starts_with("Some lines truncated to ")
}

/// The output, and what pi says after it: `[Showing lines 1-50 of 200. …]`, without the brackets.
fn split_notice(output: &str) -> (&str, Option<&str>) {
    let split = || {
        let (body, notice) = output.rsplit_once("\n\n[")?;
        let notice = notice.trim_end().strip_suffix(']')?;
        is_notice(notice).then_some((body, notice))
    };
    split().map_or((output, None), |(body, notice)| (body, Some(notice)))
}

#[cfg(test)]
mod tests {
    use pi_code_client::turns::CallStatus::{Done, Failed, Running, Streaming};
    use serde_json::json;

    use super::super::testing::{call, line, with_result};
    use super::{Outcome, Value, is_match, outcome, split_cd, split_notice};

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
        let silent = call("bash", json!({ "command": "false" }), Failed);
        let silent = with_result(silent, "Command exited with code 1", Value::Null);
        assert_eq!((line(&silent).as_str(), silent.error()), ("Command failed false exit 1", None));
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
            ("cd x&&ls -la", "x", "ls -la"),
            ("  cd x &&\n  make", "x", "make"),
            ("cd a && cd b && ls", "a", "cd b && ls"),
        ] {
            assert_eq!(split_cd(command), (Some(dir.to_owned()), rest));
        }
        for command in [
            "cd /repo",
            "cd /repo && ",
            "cdx a && b",
            "cd a | b",
            "ls && cd a",
            "cd 'a && b",
            "cd x || exit 1",
            "cd $(git rev-parse --show-toplevel) && ls",
            "bash -lc 'cd x && ls'",
        ] {
            assert_eq!(split_cd(command), (None, command));
        }
    }

    #[test]
    fn how_a_command_ended_is_read_from_the_end() {
        use Outcome::*;
        for (text, expected) in [
            ("boom\n\nCommand exited with code 2\n", (Some(Exit(2)), "boom")),
            ("Command exited with code 2\nmore", (None, "Command exited with code 2\nmore")),
            ("a\n\nCommand aborted", (Some(Aborted), "a")),
            ("Command timed out after 5 seconds", (Some(TimedOut(5)), "")),
            ("Command timed out after 1 second", (Some(TimedOut(1)), "")),
            ("Command timed out after 5", (None, "Command timed out after 5")),
            ("spawn failed", (None, "spawn failed")),
        ] {
            assert_eq!(outcome(text), expected);
        }
        assert_eq!(
            [Exit(1), Aborted, TimedOut(5)].map(Outcome::text),
            ["exit 1", "aborted", "timed out after 5s"]
        );
    }

    #[test]
    fn notices_and_context_are_not_results() {
        let limit = "100 matches limit reached";
        assert_eq!(split_notice(&format!("a\nb\n\n[{limit}]\n")), ("a\nb", Some(limit)));
        for notice in [
            "Showing lines 1-50 of 200. Use offset=51 to continue.",
            "Showing lines 1-50 of 200 (50.0KB limit). Use offset=51 to continue.",
            "12 more lines in file. Use offset=13 to continue.",
            "100 matches limit reached. Use limit=200 for more, or refine pattern. 50.0KB limit reached",
            "1000 results limit reached",
            "500 entries limit reached. Use limit=1000 for more",
            "50.0KB limit reached",
            "Some lines truncated to 500 chars. Use read tool to see full lines",
        ] {
            assert_eq!(split_notice(&format!("a\n\n[{notice}]")), ("a", Some(notice)));
        }
        for text in ["a\n\n[x]\nb", "a\n\n[package]", "a\n\n[1, 2]", "a\n\n[limit reached]", "[x]"] {
            assert_eq!(split_notice(text), (text, None));
        }
        assert!(is_match("src/a.ts:12: let a") && is_match("C:a:1: b"));
        assert!(!is_match("src/a.ts-12- let a") && !is_match("a: 1: b"));
    }
}
