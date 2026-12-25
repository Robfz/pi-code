//! Code blocks: their header, and the colours of the code.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::base::text::CodeBlock;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::highlighter::{HighlightTheme, SyntaxHighlighter};
use gpui_kit::component::{ActiveTheme as _, Rope, Sizable as _, h_flex};
use gpui_kit::*;

use crate::views::look::{Look, MICRO};

/// The header's height, of which the kit's place for a block's actions leaves out the edges.
pub const HEADER: Pixels = px(32.);
const ACTIONS: Pixels = px(24.);
/// Between the edges of the block and the kit's place for its actions, above and beside it.
const ACTIONS_INSET: Pixels = px(8.);

pub type Highlighter = dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync;

/// The block's language and a button to copy it, neither of them a part of the text that is selected.
/// They are laid across the block, in the corner that the kit has for the block's actions, and only made
/// where they are in sight: a text is laid out whole at every frame, with all its blocks.
pub struct Header {
    block: CodeBlock,
    drawn: Option<AnyElement>,
}

impl Header {
    pub fn new(block: &CodeBlock) -> Self {
        Self { block: block.clone(), drawn: None }
    }

    fn content(&self, cx: &App) -> AnyElement {
        let language = self.block.lang().unwrap_or_default().to_lowercase();
        let copy = Clipboard::new("copy").xsmall().accessibility_label("Copy code").value(self.block.code());
        h_flex()
            .size_full()
            .pl_1()
            .justify_between()
            .text_size(MICRO)
            .text_color(Look::of(cx).muted)
            .font_family(cx.theme().font_family.clone())
            .child(language)
            .child(copy)
            .into_any_element()
    }
}

impl Element for Header {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let layout = window.request_measured_layout(Style::default(), |_, available, _, _| {
            // That of the block, without the inset on the right.
            let AvailableSpace::Definite(width) = available.width else { return Size::default() };
            size(width - ACTIONS_INSET, ACTIONS)
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if !window.content_mask().bounds.intersects(&bounds) {
            return;
        }
        let above = ACTIONS_INSET - (HEADER - ACTIONS) / 2.;
        let origin = bounds.origin - point(px(0.), above);
        let mut content = self.content(cx);
        content.prepaint_as_root(origin, bounds.size.map(AvailableSpace::Definite), window, cx);
        self.drawn = Some(content);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(content) = &mut self.drawn {
            content.paint(window, cx);
        }
    }
}

/// What colours code in the theme. The same while the theme is: the kit colours a block again for
/// another one.
pub fn highlighter(cx: &App) -> Arc<Highlighter> {
    thread_local! {
        static LAST: RefCell<Option<(Arc<HighlightTheme>, Arc<Highlighter>)>> = const { RefCell::new(None) };
    }
    let theme = &cx.theme().highlight_theme;
    LAST.with_borrow_mut(|last| match last {
        Some((of, highlighter)) if Arc::ptr_eq(of, theme) => highlighter.clone(),
        _ => {
            let Look { added, removed, .. } = Look::of(cx);
            let of = theme.clone();
            let highlighter: Arc<Highlighter> = Arc::new(move |block| highlight(block, &of, added, removed));
            *last = Some((theme.clone(), highlighter.clone()));
            highlighter
        }
    })
}

/// `highlighter`, but for the code from `open` on in the Markdown. That one grows with every word, and
/// would be coloured again from its start each time.
pub fn of_stream(highlighter: Arc<Highlighter>, open: Arc<AtomicUsize>) -> Arc<Highlighter> {
    Arc::new(move |block| {
        let is_open = block.span.is_some_and(|span| span.start >= open.load(Ordering::Relaxed));
        if is_open { Vec::new() } else { highlighter(block) }
    })
}

fn highlight(
    block: &CodeBlock,
    theme: &HighlightTheme,
    added: Hsla,
    removed: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    thread_local! {
        /// By language: making one reads its grammar.
        static HIGHLIGHTERS: RefCell<HashMap<&'static str, SyntaxHighlighter>> = RefCell::default();
    }
    #[cfg(test)]
    crate::views::renders::count(&crate::views::renders::HIGHLIGHTED);
    let code = block.code();
    let language = match &*block.lang().unwrap_or_default().to_lowercase() {
        "diff" | "patch" => return highlight_diff(&code, added, removed),
        "shell" | "zsh" | "console" | "shellscript" => "bash",
        "jsx" => "tsx",
        "mjs" | "cjs" => "javascript",
        "mts" | "cts" => "typescript",
        "golang" => "go",
        language => gpui_kit::component::highlighter::Language::from_str(language).name(),
    };
    HIGHLIGHTERS.with_borrow_mut(|highlighters| {
        let highlighter = highlighters.entry(language).or_insert_with(|| SyntaxHighlighter::new(language));
        highlighter.update(None, &Rope::from_str(&code), None);
        highlighter.styles(&(0..code.len()), theme)
    })
}

/// The changed lines of a patch.
fn highlight_diff(code: &str, added: Hsla, removed: Hsla) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut start = 0;
    let lines = code.split_inclusive('\n').filter_map(|line| {
        let range = start..start + line.trim_end().len();
        start += line.len();
        let color = match line.as_bytes()[0] {
            b'+' => added,
            b'-' => removed,
            _ => return None,
        };
        Some((range, color.into()))
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{blue, red};

    use super::highlight_diff;

    #[test]
    fn a_patch_has_the_colours_of_its_changes() {
        let colors: Vec<_> = highlight_diff("@@ -1 +1 @@\n a\n-é b\n+c\n", blue(), red())
            .into_iter()
            .map(|(range, style)| (range, style.color.unwrap()))
            .collect();
        assert_eq!(colors, [(15..20, red()), (21..23, blue())]);
    }
}
