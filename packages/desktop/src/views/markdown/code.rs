//! Code blocks: their header, and the colours of the code.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use async_channel::Sender;
use gpui_kit::base::text::CodeBlock;
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::highlighter::HighlightTheme;
use gpui_kit::component::text::TextViewState;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::*;

use crate::views::look::{Look, MICRO};
use crate::views::syntax::{self, Colors, Source};

/// The header's height, of which the kit's place for a block's actions leaves out the edges.
pub const HEADER: Pixels = px(32.);
const ACTIONS: Pixels = px(24.);
/// Between the edges of the block and the kit's place for its actions, above and beside it.
const ACTIONS_INSET: Pixels = px(8.);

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

/// What the kit asks for the colours of a block, as it lays it out. It keeps what it gets for as long as
/// it is given the same one.
pub type Highlighter = dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync;

/// Colours the code of a text in the background. Until then it is plain, at the same height.
pub struct Colorer {
    asked: Arc<Asked>,
    /// Another for each time that there are more colours.
    highlighter: Rc<RefCell<Arc<Highlighter>>>,
    _task: Task<()>,
}

/// What the kit asked for, and what was found of it.
struct Asked {
    theme: Arc<HighlightTheme>,
    /// Of a patch.
    added: Hsla,
    removed: Hsla,
    /// Where the code starts that isn't complete, in the Markdown. It would be coloured again from its start
    /// with every word.
    open: AtomicUsize,
    /// By language and code. None until they are found.
    colors: Mutex<HashMap<u64, Option<Colors>>>,
    jobs: Sender<(u64, CodeBlock)>,
}

impl Colorer {
    /// `state` is notified when there are more colours.
    pub fn new(state: &Entity<TextViewState>, cx: &mut App) -> Self {
        let Look { added, removed, .. } = Look::of(cx);
        let (jobs, asked_for) = async_channel::unbounded();
        let (open, colors) = (AtomicUsize::new(usize::MAX), Mutex::default());
        let asked = Arc::new(Asked { theme: Look::syntax(cx), added, removed, open, colors, jobs });
        let highlighter = Rc::new(RefCell::new(asked.highlighter()));
        let task = cx.spawn({
            let (asked, highlighter, state) = (asked.clone(), highlighter.clone(), state.clone());
            async move |cx| {
                while let Ok(first) = asked_for.recv().await {
                    let jobs: Vec<_> = std::iter::once(first)
                        .chain(std::iter::from_fn(|| asked_for.try_recv().ok()))
                        .collect();
                    let finder = asked.clone();
                    cx.background_executor().spawn(async move { finder.find(&jobs) }).await;
                    highlighter.replace(asked.highlighter());
                    cx.update(|cx| state.update(cx, |_, cx| cx.notify()));
                }
            }
        });
        Self { asked, highlighter, _task: task }
    }

    /// Whether it colours for the theme that is shown.
    pub fn is_current(&self, cx: &App) -> bool {
        Arc::ptr_eq(&self.asked.theme, &Look::syntax(cx))
    }

    /// The code from `open` on in the Markdown isn't complete.
    pub fn set_open(&self, open: Option<usize>) {
        let was_open = self.asked.open.swap(open.unwrap_or(usize::MAX), Ordering::Relaxed);
        // The kit has a block without colours, which may be as it was.
        if was_open != usize::MAX && open.is_none() {
            self.highlighter.replace(self.asked.highlighter());
        }
    }

    pub fn highlighter(&self) -> Rc<RefCell<Arc<Highlighter>>> {
        self.highlighter.clone()
    }
}

impl Asked {
    fn highlighter(self: &Arc<Self>) -> Arc<Highlighter> {
        let this = self.clone();
        Arc::new(move |block| this.colors_of(block))
    }

    fn colors(&self) -> MutexGuard<'_, HashMap<u64, Option<Colors>>> {
        self.colors.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn colors_of(&self, block: &CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> {
        let is_open = block.span.is_some_and(|span| span.start >= self.open.load(Ordering::Relaxed));
        if is_open || block.lang().is_none() {
            return Vec::new();
        }
        let mut hasher = DefaultHasher::new();
        (block.lang(), block.code()).hash(&mut hasher);
        let key = hasher.finish();
        match self.colors().entry(key) {
            Entry::Occupied(found) => {
                let colors = found.get().iter().flatten();
                colors.map(|(range, color)| (range.clone(), (*color).into())).collect()
            }
            Entry::Vacant(place) => {
                place.insert(None);
                let _ = self.jobs.try_send((key, block.clone()));
                Vec::new()
            }
        }
    }

    fn find(&self, jobs: &[(u64, CodeBlock)]) {
        for (key, block) in jobs {
            #[cfg(test)]
            crate::views::renders::count(&crate::views::renders::HIGHLIGHTED);
            let code = block.code();
            let colors = match syntax::language(&block.lang().unwrap_or_default()) {
                Some(language) if language == "diff" => highlight_diff(&code, self.added, self.removed),
                Some(language) => syntax::highlight(&language, &[Source::whole(&code)], &self.theme),
                None => continue,
            };
            self.colors().insert(*key, Some(colors));
        }
    }
}

/// The changed lines of a patch.
fn highlight_diff(code: &str, added: Hsla, removed: Hsla) -> Colors {
    let mut start = 0;
    let lines = code.split_inclusive('\n').filter_map(|line| {
        let range = start..start + line.trim_end().len();
        start += line.len();
        let color = match line.as_bytes()[0] {
            b'+' => added,
            b'-' => removed,
            _ => return None,
        };
        Some((range, color))
    });
    lines.collect()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{blue, red};

    use super::highlight_diff;

    #[test]
    fn a_patch_has_the_colours_of_its_changes() {
        let colors = highlight_diff("@@ -1 +1 @@\n a\n-é b\n+c\n", blue(), red());
        assert_eq!(colors, [(15..20, red()), (21..23, blue())]);
    }
}
