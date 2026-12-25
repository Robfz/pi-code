//! What the composer completes and runs from its text: slash commands, `!` commands and `@file`
//! mentions. A port of `packages/web/src/features/conversation/slash-commands.ts`; mentions are this
//! client's own.

use std::collections::HashSet;
use std::ops::Range;

use pi_code_client::protocol::SlashCommand;

/// A command run by this client; every other one goes to pi as a prompt.
#[derive(Debug, PartialEq)]
pub struct Builtin {
    pub name: &'static str,
    description: &'static str,
    pub argument_hint: Option<&'static str>,
    /// Only pi's terminal client has it.
    pub tui_only: bool,
}

const fn builtin(name: &'static str, description: &'static str) -> Builtin {
    Builtin { name, description, argument_hint: None, tui_only: false }
}

const fn with_argument(name: &'static str, description: &'static str, hint: &'static str) -> Builtin {
    Builtin { argument_hint: Some(hint), ..builtin(name, description) }
}

const fn tui_only(name: &'static str, description: &'static str) -> Builtin {
    Builtin { tui_only: true, ..builtin(name, description) }
}

static BUILTINS: [Builtin; 25] = [
    builtin("new", "Start a new session"),
    builtin("resume", "Resume a different session"),
    with_argument("name", "Set session display name", "<name>"),
    with_argument("model", "Select model", "[provider/model]"),
    with_argument("thinking", "Set thinking level", "[level]"),
    with_argument("compact", "Manually compact the session context", "[instructions]"),
    builtin("tree", "Navigate session tree (switch branches)"),
    builtin("fork", "Create a new fork from a previous user message"),
    builtin("clone", "Duplicate the current session at the current position"),
    builtin("session", "Show session info and stats"),
    builtin("copy", "Copy last agent message to clipboard"),
    builtin("diff", "Show the project's git diff"),
    tui_only("settings", "Open settings menu"),
    tui_only("login", "Configure provider authentication"),
    tui_only("logout", "Remove provider authentication"),
    tui_only("trust", "Save project trust decision for future sessions"),
    tui_only("export", "Export session"),
    tui_only("share", "Share session as a secret GitHub gist"),
    tui_only("import", "Import and resume a session from a JSONL file"),
    tui_only("reload", "Reload keybindings, extensions, skills, prompts, themes, and context files"),
    tui_only("scoped-models", "Enable/disable models for Ctrl+P cycling"),
    tui_only("hotkeys", "Show all keyboard shortcuts"),
    tui_only("changelog", "Show changelog entries"),
    tui_only("bug", "Report a bug to the Pi developers"),
    tui_only("quit", "Quit pi"),
];

pub fn find_builtin(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|command| command.name == name)
}

/// A command in the completion menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub name: String,
    pub description: String,
    /// `built-in`, `extension`, `skill` or `template`.
    pub source: &'static str,
    /// The client's own command, if it is one.
    pub builtin: Option<&'static Builtin>,
}

/// The commands whose name starts with `query`, then those containing it, built-ins first.
pub fn suggest(commands: &[SlashCommand], query: &str) -> Vec<Suggestion> {
    let builtins = BUILTINS.iter().map(|command| Suggestion {
        name: command.name.into(),
        description: command.description.into(),
        source: "built-in",
        builtin: Some(command),
    });
    // The server's own extension commands start with `pi-code`.
    let pi = commands.iter().filter(|c| !c.name.starts_with("pi-code")).map(|command| Suggestion {
        name: command.name.clone(),
        description: command.description.clone().unwrap_or_default(),
        source: match command.source.as_str() {
            "skill" => "skill",
            "prompt" => "template",
            _ => "extension",
        },
        builtin: None,
    });
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    let (prefixed, others): (Vec<_>, Vec<_>) = builtins
        .chain(pi)
        .filter(|item| item.name.to_lowercase().contains(&query) && seen.insert(item.name.clone()))
        .partition(|item| item.name.to_lowercase().starts_with(&query));
    prefixed.into_iter().chain(others).collect()
}

/// The command name being typed, while the text is a lone `/word`.
pub fn slash_query(text: &str) -> Option<&str> {
    text.strip_prefix('/').filter(|name| !name.contains(char::is_whitespace))
}

/// `/name args` as its name and trimmed args.
pub fn parse_slash(text: &str) -> Option<(&str, &str)> {
    let command = text.trim().strip_prefix('/')?;
    let (name, args) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
    (!name.is_empty()).then_some((name, args.trim()))
}

/// Splits a leading `/skill:name`, which pi expands only at the start of a message, from its args.
pub fn split_skill_command(typed: &str) -> Option<(&str, &str)> {
    let name = typed.strip_prefix("/skill:")?;
    let end = typed.len() - name.len() + name.find(char::is_whitespace).unwrap_or(name.len());
    (end > "/skill:".len()).then(|| (&typed[..end], typed[end..].trim_start()))
}

#[derive(Debug, PartialEq)]
pub struct Bash<'a> {
    pub command: &'a str,
    pub exclude_from_context: bool,
}

/// `!command`, or `!!command` to keep it out of the context.
pub fn parse_bash(text: &str) -> Option<Bash<'_>> {
    let command = text.trim().strip_prefix('!')?;
    let excluded = command.strip_prefix('!');
    let command = excluded.unwrap_or(command).trim();
    (!command.is_empty()).then_some(Bash { command, exclude_from_context: excluded.is_some() })
}

/// An `@path` being typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// The bytes it takes in the text.
    pub range: Range<usize>,
    pub query: String,
}

/// The mention the caret is in: `@path` or `@"path with spaces`, at the start or after whitespace.
pub fn mention(text: &str, caret: usize) -> Option<Mention> {
    let before = text.get(..caret)?;
    let quoted = before.rfind("@\"").filter(|at| !before[at + 2..].contains(['"', '\n']));
    let start = quoted.unwrap_or_else(|| before.trim_end_matches(|c: char| !c.is_whitespace()).len());
    if before[..start].chars().next_back().is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let query = before[start..].strip_prefix('@')?;
    let (query, end) = match quoted {
        Some(_) => (&query[1..], caret + usize::from(text[caret..].starts_with('"'))),
        None => (query, caret + text[caret..].find(char::is_whitespace).unwrap_or(text.len() - caret)),
    };
    Some(Mention { range: start..end, query: query.into() })
}

/// The text that mentions the file at `path`.
pub fn mention_text(path: &str) -> String {
    if path.contains(char::is_whitespace) { format!("@\"{path}\" ") } else { format!("@{path} ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(name: &str, source: &str) -> SlashCommand {
        SlashCommand { name: name.into(), description: None, source: source.into() }
    }

    fn names(commands: &[SlashCommand], query: &str) -> Vec<String> {
        suggest(commands, query).into_iter().map(|item| item.name).collect()
    }

    #[test]
    fn suggestions_are_the_builtins_then_pi_commands() {
        let commands = [
            command("mcp-auth", "extension"),
            command("skill:review", "skill"),
            command("commit", "prompt"),
            command("pi-code-tree", "extension"),
            command("new", "extension"),
        ];
        let all = suggest(&commands, "");
        assert_eq!(all.len(), BUILTINS.len() + 3);
        assert_eq!((all[0].name.as_str(), all[0].source), ("new", "built-in"));
        let sources: Vec<_> = all[BUILTINS.len()..].iter().map(|c| (c.name.as_str(), c.source)).collect();
        assert_eq!(sources, [("mcp-auth", "extension"), ("skill:review", "skill"), ("commit", "template")]);
        assert_eq!(names(&commands, "CO"), ["compact", "copy", "commit", "scoped-models"]);
        assert_eq!(names(&commands, "rev"), ["skill:review"]);
        assert!(names(&commands, "nope").is_empty());
    }

    #[test]
    fn slash_commands_are_parsed() {
        assert_eq!(slash_query("/co"), Some("co"));
        assert_eq!(slash_query("/"), Some(""));
        assert_eq!(slash_query("/name x"), None);
        assert_eq!(slash_query("hello"), None);
        assert_eq!(parse_slash("/name  My session "), Some(("name", "My session")));
        assert_eq!(parse_slash("/tree"), Some(("tree", "")));
        assert_eq!(parse_slash("not /a command"), None);
        assert_eq!(parse_slash("/ x"), None);
        assert_eq!(split_skill_command("/skill:review check\nit"), Some(("/skill:review", "check\nit")));
        assert_eq!(split_skill_command("/skill:review"), Some(("/skill:review", "")));
        assert_eq!(split_skill_command("/skill: x"), None);
        assert_eq!(split_skill_command("/commit"), None);
    }

    #[test]
    fn bash_commands_are_parsed() {
        let bash = |command, exclude_from_context| Some(Bash { command, exclude_from_context });
        assert_eq!(parse_bash("!ls -la"), bash("ls -la", false));
        assert_eq!(parse_bash("!! git status"), bash("git status", true));
        assert_eq!(parse_bash("!"), None);
        assert_eq!(parse_bash("!! "), None);
        assert_eq!(parse_bash("hello!"), None);
    }

    /// The mention at the `|` of `text`: what it replaces, and its query.
    fn mentioned(text: &str) -> Option<(String, String)> {
        let caret = text.find('|').unwrap();
        let text = text.replacen('|', "", 1);
        mention(&text, caret).map(|m| (text[m.range].to_owned(), m.query))
    }

    #[test]
    fn mentions_start_a_word() {
        let found = |replaced: &str, query: &str| Some((replaced.to_owned(), query.to_owned()));
        assert_eq!(mentioned("@|"), found("@", ""));
        assert_eq!(mentioned("see @src/a|"), found("@src/a", "src/a"));
        assert_eq!(mentioned("é\n@src|/a.ts now"), found("@src/a.ts", "src"));
        assert_eq!(mentioned("see @\"my dir/a|\" now"), found("@\"my dir/a\"", "my dir/a"));
        assert_eq!(mentioned("see @\"my di|"), found("@\"my di", "my di"));
        assert_eq!(mentioned("see @\"my dir/a.ts\" |"), None);
        assert_eq!(mentioned("me@example|"), None);
        assert_eq!(mentioned("|@src"), None);
        assert_eq!(mentioned("@src |"), None);
        assert_eq!(mention("@é", 2), None);
    }

    #[test]
    fn mentions_quote_paths_with_spaces() {
        assert_eq!(mention_text("src/a.ts"), "@src/a.ts ");
        assert_eq!(mention_text("my dir/a.ts"), "@\"my dir/a.ts\" ");
    }
}
