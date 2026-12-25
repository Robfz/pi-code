//! The colours of code, found in the background: parsing takes milliseconds, and compiling a language's
//! queries tens of them, once. For `Lines` and for the code in Markdown.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{LazyLock, Mutex};

use gpui_kit::component::Rope;
use gpui_kit::component::highlighter::{HighlightTheme, LanguageRegistry, SyntaxHighlighter};
use gpui_kit::{Hsla, SharedString};

/// Ranges of a text and their colour, in order.
pub type Colors = Vec<(Range<usize>, Hsla)>;

/// Code that is parsed as a whole, from lines that are shown elsewhere or not at all.
#[derive(Default)]
pub struct Source {
    code: String,
    /// The parts of it that are shown: where they are here, and where they start in the text shown.
    shown: Vec<(Range<usize>, usize)>,
}

impl Source {
    /// All of `code`, shown as it is.
    pub fn whole(code: &str) -> Self {
        Self { code: code.to_owned(), shown: vec![(0..code.len(), 0)] }
    }

    /// Adds a line. `at` is where it is in the text shown.
    pub fn push(&mut self, line: &str, at: Option<usize>) {
        let start = self.code.len();
        self.code.push_str(line);
        self.shown.extend(at.map(|at| (start..self.code.len(), at)));
        self.code.push('\n');
    }
}

/// The language of the file at `path`, when it is one that can be highlighted.
pub fn language_of(path: &str) -> Option<SharedString> {
    language(path.rsplit('/').next()?.rsplit_once('.')?.1)
}

/// The language that goes by this name or extension, when it is one that can be highlighted.
pub fn language(name: &str) -> Option<SharedString> {
    let name = name.to_lowercase();
    let language = match &*name {
        "mts" | "cts" => "typescript",
        "mjs" | "cjs" => "javascript",
        "jsx" => "tsx",
        "jsonl" => "json",
        "htm" | "xml" | "svg" | "vue" => "html",
        "zsh" | "shell" | "console" | "shellscript" => "bash",
        "patch" => "diff",
        "golang" => "go",
        name => name,
    };
    let config = LanguageRegistry::singleton().language(language)?;
    config.has_grammar().then_some(config.name)
}

/// The colours of what is shown of `sources`.
pub fn highlight(language: &str, sources: &[Source], theme: &HighlightTheme) -> Colors {
    /// Those not in use, by language.
    static HIGHLIGHTERS: LazyLock<Mutex<HashMap<String, SyntaxHighlighter>>> = LazyLock::new(Mutex::default);
    let lock = || HIGHLIGHTERS.lock().unwrap_or_else(|error| error.into_inner());
    let idle = lock().remove(language);
    let mut highlighter = idle.unwrap_or_else(|| SyntaxHighlighter::new(language));
    let mut colors = Colors::new();
    for source in sources {
        highlighter.update(None, &Rope::from_str(&source.code), None);
        let mut parts = source.shown.iter().peekable();
        for (range, style) in highlighter.styles(&(0..source.code.len()), theme) {
            let Some(color) = style.color else { continue };
            while parts.next_if(|(part, _)| part.end <= range.start).is_some() {}
            for (part, at) in parts.clone().take_while(|(part, _)| part.start < range.end) {
                let (start, end) = (range.start.max(part.start), range.end.min(part.end));
                if start < end {
                    colors.push((at + start - part.start..at + end - part.start, color));
                }
            }
        }
    }
    // Its tree is many times the size of the code.
    highlighter.update(None, &Rope::new(), None);
    lock().insert(language.to_owned(), highlighter);
    colors.sort_unstable_by_key(|(range, _)| range.start);
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_go_by_the_name_of_the_file() {
        let name = |path| language_of(path).map(|name| name.to_string());
        for (path, expected) in [
            ("x/Main.TSX", "tsx"),
            ("a.mts", "typescript"),
            ("a.jsx", "tsx"),
            ("a.d/b.rs", "rust"),
            ("c.yml", "yaml"),
            ("README.md", "markdown"),
            ("Cargo.toml", "toml"),
            ("run.zsh", "bash"),
            ("log.jsonl", "json"),
        ] {
            assert_eq!(name(path).as_deref(), Some(expected), "{path}");
        }
        for path in ["notes", "a.rs/notes", "a.txt", "a.unknown", ""] {
            assert_eq!(name(path), None, "{path}");
        }
    }

    #[test]
    fn colours_are_placed_where_the_code_is_shown() {
        let theme = HighlightTheme::default_light();
        let keyword = theme.style("keyword").unwrap().color.unwrap();
        let mut source = Source::default();
        source.push("let a = 1;", Some(100));
        source.push("/* let b = 2;", None);
        source.push("let */ let c = 3;", Some(200));
        let colors = highlight("rust", &[source], &theme);
        let keywords: Vec<_> =
            colors.iter().filter(|(_, color)| *color == keyword).map(|(range, _)| range.clone()).collect();
        assert_eq!(keywords, [100..103, 207..210]);
        assert!(colors.iter().any(|(range, _)| *range == (200..206)), "the end of the comment");
    }
}
