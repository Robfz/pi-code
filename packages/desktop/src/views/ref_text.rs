//! References in the transcript, as links: what a click on one opens, and plain text that has some.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::{SelectableText, TextSelection};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::refs::{Ref, find_refs};

use super::look::Look;
use crate::store::Store;
use crate::visible::visible;

/// Opens what the reference names in the review pane, on a click on it. Returns whether it did: the end of a
/// drag that selected text isn't a click.
pub fn open(store: &WeakEntity<Store>, reference: &Ref, window: &mut Window, cx: &mut App) -> bool {
    if TextSelection::has_selection(window, cx) {
        return false;
    }
    cx.stop_propagation();
    let _ = store.update(cx, |store, cx| match reference {
        Ref::Lines(lines) => store.open_reference(lines.clone(), cx),
        Ref::Pr(number) => store.open_pr(*number, cx),
    });
    true
}

/// A plain text with its references, found once.
pub struct RefText {
    pub text: SharedString,
    refs: Rc<[(Range<usize>, Ref)]>,
}

impl RefText {
    pub fn new(text: &str) -> Self {
        Self { text: text.to_owned().into(), refs: find_refs(text).into() }
    }

    /// The text, to be selected with the texts around it. `id` is unique in the transcript.
    pub fn render(&self, id: SharedString, store: &Entity<Store>, cx: &App) -> impl IntoElement + use<> {
        let link = Look::of(cx).link;
        let refs = self.refs.iter().map(|(range, _)| (range.clone(), link.into()));
        let text = SelectableText::new(id.clone(), self.text.clone()).in_paint_order().highlights(refs);
        div()
            .id(SharedString::from(format!("{id}:refs")))
            .relative()
            .cursor_text()
            .child(text)
            .when(!self.refs.is_empty(), |el| el.child(self.links(store.downgrade(), link)))
    }

    /// What is over the references in sight, to be clicked.
    fn links(&self, store: WeakEntity<Store>, color: Hsla) -> impl IntoElement + use<> {
        let (text, refs) = (self.text.clone(), self.refs.clone());
        let place = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            // The text under this doesn't say where its words are. The same one in the same width has them in
            // the same places.
            let styled = StyledText::new(text.clone());
            let layout = styled.layout().clone();
            let available = size(bounds.size.width.into(), AvailableSpace::MinContent);
            styled.into_any_element().prepaint_as_root(bounds.origin, available, window, cx);
            let sight = window.content_mask().bounds;
            let mut links = Vec::new();
            for (nth, (ix, place)) in places(&layout, &refs).into_iter().enumerate() {
                if !place.intersects(&sight) {
                    continue;
                }
                let (refs, store) = (refs.clone(), store.clone());
                let mut link = div()
                    .id(("reference", nth))
                    .test_support()
                    .role(Role::Link)
                    .aria_label(visible(text[refs[ix].0.clone()].to_owned()))
                    .w(place.size.width)
                    .h(place.size.height)
                    .cursor_pointer()
                    .hover(|link| link.border_b_1().border_color(color))
                    .on_click(move |_, window, cx| {
                        open(&store, &refs[ix].1, window, cx);
                    })
                    .into_any_element();
                link.prepaint_as_root(place.origin, place.size.into(), window, cx);
                links.push(link);
            }
            links
        };
        let paint = |_, links: Vec<AnyElement>, window: &mut Window, cx: &mut App| {
            for mut link in links {
                link.paint(window, cx);
            }
        };
        canvas(place, paint).absolute().inset_0()
    }
}

/// Where the ranges are in the text, each once for every row it is on. They are in order.
fn places(layout: &TextLayout, refs: &[(Range<usize>, Ref)]) -> Vec<(usize, Bounds<Pixels>)> {
    let (left, mut top, height) = (layout.bounds().left(), layout.bounds().top(), layout.line_height());
    let mut places = Vec::new();
    let mut line_start = 0;
    let mut next = 0;
    for line in layout.line_layouts() {
        let wraps = line.wrap_boundaries.iter();
        let wraps = wraps.map(|wrap| line.unwrapped_layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix].index);
        let mut start = 0;
        for end in wraps.chain([line.len()]) {
            while refs.get(next).is_some_and(|(range, _)| range.end <= line_start + start) {
                next += 1;
            }
            let on_row = refs[next..].iter().take_while(|(range, _)| range.start < line_start + end);
            for (ix, (range, _)) in on_row.enumerate() {
                let x = |at: usize| line.unwrapped_layout.x_for_index(at.clamp(start, end));
                let from = x(range.start.saturating_sub(line_start)) - x(start);
                let to = x(range.end - line_start) - x(start);
                places.push((next + ix, Bounds::new(point(left + from, top), size(to - from, height))));
            }
            start = end;
            top += height;
        }
        line_start += line.len() + 1;
    }
    places
}
