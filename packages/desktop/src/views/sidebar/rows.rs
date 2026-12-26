//! The items of the sidebar in gpui's list, which draws those in sight. The height of every item is known, so
//! where each one is follows from the items alone, drawn or not.

use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

use gpui_kit::*;
use pi_code_client::overview::{Item, Key, Section};

/// A conversation: two lines.
const ROW: Pixels = px(56.);
/// A heading or a label.
pub const LABEL: Pixels = px(32.);
/// Over a heading and over the label of a group.
pub const GAP: Pixels = px(12.);
/// Between a heading or a label and what is under it.
pub const UNDER: Pixels = px(4.);
/// Under the last item. The list fades out over as much.
pub const FADE: Pixels = px(24.);
/// Drawn ahead of what is in sight, so that the list knows how far it can be scrolled.
const AHEAD: Pixels = px(600.);

pub fn height(item: &Item) -> Pixels {
    match item {
        Item::Heading(_) => GAP + LABEL + UNDER,
        Item::Group(group) if group.collapsed => GAP + LABEL,
        Item::Group(_) => GAP + LABEL + UNDER,
        Item::Checkout(_) => LABEL,
        Item::Row(_) => ROW,
    }
}

/// Whether the keyboard has something to focus in it.
fn is_focusable(item: &Item) -> bool {
    match item {
        Item::Heading(_) => false,
        Item::Group(group) => group.can_collapse,
        Item::Checkout(_) | Item::Row(_) => true,
    }
}

pub struct Rows {
    list: ListState,
    items: Vec<Item>,
    /// Of each item. It holds those of the controls in it: the list draws the item that has the focus also
    /// when it is out of sight.
    focus: Vec<FocusHandle>,
    /// How far down each item starts, and at the end where the last one ends.
    tops: Vec<Pixels>,
}

impl Rows {
    pub fn new() -> Self {
        let list = ListState::new(0, ListAlignment::Top, AHEAD);
        Self { list, items: Vec::new(), focus: Vec::new(), tops: vec![px(0.)] }
    }

    pub fn list(&self) -> &ListState {
        &self.list
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn get(&self, ix: usize) -> Option<(&Item, &FocusHandle)> {
        Some((self.items.get(ix)?, &self.focus[ix]))
    }

    /// Shows other items, without the first heading: `section` has it. What stays in sight stays where it is,
    /// unless the list is at its top, where what comes first is to be seen.
    pub fn set(&mut self, mut items: Vec<Item>, cx: &App) {
        if matches!(items.first(), Some(Item::Heading(_))) {
            items.remove(0);
        }
        let old_keys: Vec<Key> = self.items.iter().map(Item::key).collect();
        let keys: Vec<Key> = items.iter().map(Item::key).collect();
        let kept = kept(&old_keys, &keys);
        let scrolled = self.scrolled();
        let held = kept.iter().find(|(old, _)| self.tops[old + 1] > scrolled).copied();
        let held = held.map(|(old, new)| (new, self.tops[old] - scrolled));

        let mut focus: HashMap<Key, FocusHandle> = old_keys.into_iter().zip(self.focus.drain(..)).collect();
        let handle = |key| focus.remove(key).unwrap_or_else(|| cx.focus_handle());
        self.focus = keys.iter().map(handle).collect();

        let starts = [(0, 0)].into_iter().chain(kept.iter().map(|(old, new)| (old + 1, new + 1)));
        let ends = kept.iter().copied().chain([(self.items.len(), items.len())]);
        let gaps: Vec<_> = starts.zip(ends).map(|(start, end)| (start.0..end.0, start.1..end.1)).collect();
        for (old, new) in gaps.into_iter().rev().filter(|(old, new)| !old.is_empty() || !new.is_empty()) {
            self.list.splice_focusable(old, self.focus[new].iter().cloned().map(Some));
        }
        for (old, new) in kept {
            if height(&self.items[old]) != height(&items[new]) {
                self.list.remeasure_items(new..new + 1);
            }
        }

        self.items = items;
        self.tops.truncate(1);
        for item in &self.items {
            self.tops.push(self.tops[self.tops.len() - 1] + height(item));
        }
        self.scroll_to(match held {
            _ if scrolled <= px(0.) => px(0.),
            Some((ix, y)) if y < self.list.viewport_bounds().size.height => self.tops[ix] - y,
            // All that was in sight went, and this is what followed it.
            Some((ix, _)) => self.tops[ix],
            None => scrolled,
        });
    }

    /// How far down what is at the top of the viewport is.
    fn scrolled(&self) -> Pixels {
        let top = self.list.logical_scroll_top();
        self.tops[top.item_ix.min(self.items.len())] + top.offset_in_item
    }

    fn scroll_to(&self, y: Pixels) {
        let y = y.max(px(0.));
        let item_ix = self.tops.partition_point(|top| *top <= y) - 1;
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: y - self.tops[item_ix] });
    }

    /// The section at the top of a viewport of this height, until the next heading or label is past it.
    pub fn section(&self, viewport: Pixels) -> Option<Section> {
        // The list is scrolled back to its end only when it is laid out.
        let end = self.tops[self.items.len()] + FADE - viewport;
        let top = self.scrolled().min(end).max(px(0.));
        let first = self.tops.partition_point(|y| *y <= top) - 1;
        let section = |ix: usize| match self.items.get(ix)? {
            Item::Row(item) => Some(item.section),
            Item::Heading(_) | Item::Group(_) | Item::Checkout(_) => None,
        };
        section(first).or_else(|| section(first.checked_sub(1)?)).flatten()
    }

    /// The items that are at least in part in a viewport of this height.
    pub fn in_sight(&self, viewport: Pixels) -> &[Item] {
        let top = self.scrolled();
        let first = self.tops.partition_point(|y| *y <= top) - 1;
        let end = self.tops.partition_point(|y| *y < top + viewport).min(self.items.len());
        self.items.get(first..end).unwrap_or_default()
    }

    /// Whether the middle of the item is in sight.
    fn is_in_sight(&self, ix: usize, viewport: Pixels) -> bool {
        let y = (self.tops[ix] + self.tops[ix + 1]) / 2. - self.scrolled();
        y >= px(0.) && y <= viewport - FADE
    }

    /// Scrolls as little as shows these items, clear of the edges.
    fn reveal(&self, items: Range<usize>, viewport: Pixels) {
        let top = self.scrolled();
        let (first, last) = (self.tops[items.start] - FADE, self.tops[items.end] + FADE);
        if first < top || last - first > viewport {
            self.scroll_to(first);
        } else if last > top + viewport {
            self.scroll_to(last - viewport);
        }
    }

    /// Brings the open conversation in sight in its group, unless it is in sight anywhere. Returns whether it
    /// is among the items.
    pub fn reveal_current(&self, viewport: Pixels) -> bool {
        let is_current = |item: &Item| match item {
            Item::Row(row) => row.is_current,
            Item::Group(group) => group.is_current,
            Item::Heading(_) | Item::Checkout(_) => false,
        };
        let mut current = (0..self.items.len()).filter(|ix| is_current(&self.items[*ix]));
        if current.clone().any(|ix| self.is_in_sight(ix, viewport)) {
            return true;
        }
        let Some(ix) = current.next_back() else { return false };
        self.reveal(ix..ix + 1, viewport);
        true
    }

    /// The item with the focus.
    pub fn focused(&self, window: &Window, cx: &App) -> Option<usize> {
        self.focus.iter().position(|focus| focus.contains_focused(window, cx))
    }

    /// Brings the item in sight that got the focus from the keyboard, and with it a part of the next ones to
    /// focus: what isn't drawn can't be tabbed to.
    pub fn reveal_focused(&self, ix: usize, viewport: Pixels) {
        let before = self.items[..ix].iter().rev().take_while(|item| !is_focusable(item)).count();
        let after = self.items[ix + 1..].iter().take_while(|item| !is_focusable(item)).count();
        self.reveal(ix - before..ix + 1 + after, viewport);
    }
}

/// The items that stay, by their places before and after: as many as are still in the same order. The others came,
/// went or moved.
fn kept<K: Eq + Hash>(old: &[K], new: &[K]) -> Vec<(usize, usize)> {
    let places: HashMap<&K, usize> = old.iter().enumerate().map(|(ix, key)| (key, ix)).collect();
    // The longest increasing subsequence of the places before. Each has the one that is before it there, and
    // `ends` the one that ends the best subsequence of every length.
    let mut found: Vec<(usize, usize, Option<usize>)> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    for (ix, key) in new.iter().enumerate() {
        let Some(place) = places.get(key) else { continue };
        let length = ends.partition_point(|end| found[*end].0 < *place);
        let before = length.checked_sub(1).map(|ix| ends[ix]);
        match ends.get_mut(length) {
            Some(end) => *end = found.len(),
            None => ends.push(found.len()),
        }
        found.push((*place, ix, before));
    }
    let mut next = ends.last().copied();
    let mut kept = Vec::with_capacity(ends.len());
    while let Some((old, new, before)) = next.map(|ix| found[ix]) {
        kept.push((old, new));
        next = before;
    }
    kept.reverse();
    kept
}

#[cfg(test)]
mod tests {
    use super::kept;

    fn keys(keys: &str) -> Vec<char> {
        keys.chars().collect()
    }

    #[test]
    fn what_moved_comes_and_goes_and_the_rest_stays() {
        for (old, new, expected) in [
            ("", "ab", ""),
            ("ab", "", ""),
            ("abc", "abc", "abc"),
            ("abcd", "cabd", "abd"),
            ("abcd", "bcda", "bcd"),
            ("abcd", "xbydz", "bd"),
            ("abcdef", "fadbce", "abce"),
        ] {
            let (old, new) = (keys(old), keys(new));
            let kept = kept(&old, &new);
            assert!(kept.is_sorted_by(|a, b| a.0 < b.0 && a.1 < b.1));
            assert!(kept.iter().all(|(before, after)| old[*before] == new[*after]));
            assert_eq!(kept.iter().map(|(before, _)| old[*before]).collect::<String>(), expected);
        }
    }
}
