//! A row of the session's tree: its lines, what it is, what it says, and at its end its time or what can be done
//! with it.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::format::relative_time;
use pi_code_client::tree::{Elbow, RowKind};

use super::Tree;
use crate::views::clock::now_ms;
use crate::views::look::{Look, MICRO, SMALL_ICON, STEP};
use crate::views::panels::Panels;
use crate::visible::visible;

/// Rows and columns, with lines of 1px in them and nodes of odd sizes around these, so that all is on whole pixels.
pub const ROW: Pixels = px(28.);
const COLUMN: Pixels = px(14.);
const LINE_X: Pixels = px(6.);
const LINE_Y: Pixels = px(13.);
const LINE: Pixels = px(1.);

/// How wide the rows get.
const WIDTH: Pixels = px(768.);
/// The part of the pane that the lines can take.
const LINES: f32 = 0.4;
/// A button at the end of a row.
const ACTION: Pixels = px(24.);
/// The hover group of a row.
const GROUP: &str = "row";

#[derive(Clone, Copy)]
enum Node {
    Current,
    OnPath,
    /// On a branch that the session isn't on.
    Off,
}

/// What is drawn to the left of a row: a column for each branch it is in, then its node.
struct Gutter {
    /// From the nearest column out, whether a line crosses the row there.
    lines: Vec<bool>,
    elbow: Option<Elbow>,
    links_up: bool,
    links_down: bool,
    node: Node,
}

impl Gutter {
    fn width(&self) -> Pixels {
        COLUMN * (self.lines.len() + 1) as f32
    }

    fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &App) {
        let theme = cx.theme();
        let color = theme.muted_foreground.opacity(0.35);
        let mut rect = |column: usize, x: Range<Pixels>, y: Range<Pixels>| {
            let corner = origin + point(COLUMN * column as f32, px(0.));
            let bounds = Bounds::from_corners(corner + point(x.start, y.start), corner + point(x.end, y.end));
            window.paint_quad(fill(bounds, color));
        };
        let vertical = LINE_X..LINE_X + LINE;
        let node = self.lines.len();
        for (ix, crosses) in self.lines.iter().enumerate() {
            let column = node - 1 - ix;
            match self.elbow.filter(|_| ix == 0) {
                None if *crosses => rect(column, vertical.clone(), px(0.)..ROW),
                None => {}
                Some(elbow) => {
                    let top = if elbow == Elbow::First { LINE_Y } else { px(0.) };
                    let bottom = if elbow == Elbow::Last { LINE_Y } else { ROW };
                    rect(column, vertical.clone(), top..bottom);
                    // As far as the node, in the next column.
                    rect(column, LINE_X..COLUMN + LINE_X, LINE_Y..LINE_Y + LINE);
                }
            }
        }
        if self.links_up {
            rect(node, vertical.clone(), px(0.)..LINE_Y);
        }
        if self.links_down {
            rect(node, vertical, LINE_Y..ROW);
        }

        let center = origin + point(COLUMN * node as f32 + LINE_X + LINE / 2., LINE_Y + LINE / 2.);
        let mut circle = |diameter: Pixels, color: Hsla, border: Option<Hsla>| {
            let bounds = Bounds::centered_at(center, size(diameter, diameter));
            let width = if border.is_some() { LINE } else { px(0.) };
            let border = border.unwrap_or(color);
            window.paint_quad(quad(bounds, diameter / 2., color, width, border, BorderStyle::Solid));
        };
        match self.node {
            Node::Current => {
                circle(px(15.), theme.primary.opacity(0.3), None);
                circle(px(11.), theme.primary, None);
            }
            Node::OnPath => circle(px(9.), theme.primary, None),
            Node::Off => circle(px(9.), Look::of(cx).side, Some(theme.muted_foreground.opacity(0.6))),
        }
    }

    fn render(self) -> impl IntoElement {
        let width = self.width();
        canvas(|_, _, _| (), move |bounds, (), window, cx| self.paint(bounds.origin, window, cx))
            .flex_none()
            .w(width)
            .h(ROW)
    }
}

/// A small label at the end of a row.
fn badge(id: &'static str) -> Stateful<Div> {
    h_flex().id(id).flex_none().h(px(16.)).px_1p5().gap_0p5().rounded_full().text_size(px(11.))
}

impl Tree {
    /// How many columns to leave out on the left of the rows at these places, so that the deepest of them has room
    /// for its text. All of them move by as much, so that the lines still meet.
    pub(super) fn skipped_columns(&self, places: Range<usize>, cx: &App) -> usize {
        let pane = cx.try_global::<Panels>().and_then(|panels| panels.pane).unwrap_or(WIDTH);
        let room = (pane.min(WIDTH) * LINES / COLUMN) as usize;
        let depths = self.shown[places].iter().map(|ix| self.tree.rows()[*ix].depth);
        depths.max().unwrap_or(0).saturating_sub(room)
    }

    fn gutter(&self, ix: usize, is_collapsed: bool, skipped: usize) -> Gutter {
        let row = &self.tree.rows()[ix];
        Gutter {
            lines: self.tree.lines(ix).take(row.depth.saturating_sub(skipped)).collect(),
            elbow: row.elbow,
            links_up: row.links_up,
            links_down: row.children > 0 && !is_collapsed,
            node: match row.on_path {
                _ if self.tree.current() == Some(ix) => Node::Current,
                true => Node::OnPath,
                false => Node::Off,
            },
        }
    }

    /// Hides or shows the branches of the row. The others have an empty place there, so that the texts of a
    /// branch start at the same one.
    fn render_toggle(&self, ix: usize, is_collapsed: bool, cx: &mut Context<Self>) -> AnyElement {
        let row = &self.tree.rows()[ix];
        let place = div().flex_none().size(px(16.)).ml(px(-4.));
        if !row.is_branch_point() {
            return place.into_any_element();
        }
        let (icon, label) = match is_collapsed {
            true => (IconName::ChevronRight, "Expand branches"),
            false => (IconName::ChevronDown, "Collapse branches"),
        };
        let entry = row.id().to_owned();
        let button = Button::new("toggle")
            .ghost()
            .xsmall()
            .size(px(16.))
            .p_0()
            .tab_stop(false)
            .icon(Icon::new(icon).size(SMALL_ICON).text_color(Look::of(cx).muted))
            .accessibility_label(label)
            .tooltip(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.focus.focus(window, cx);
                this.toggle(&entry, cx);
            }));
        place.child(button).into_any_element()
    }

    /// What can be done with the row. They can be reached with the keyboard in the selected one.
    fn render_actions(&self, ix: usize, is_selected: bool, cx: &mut Context<Self>) -> Div {
        let row = &self.tree.rows()[ix];
        let is_current = self.tree.current() == Some(ix);
        let why = self.blocked.map(|blocked| blocked.reason());
        let action = |id: &'static str, icon: IconName, label: &'static str| {
            Button::new(id)
                .ghost()
                .xsmall()
                .size(ACTION)
                .icon(Icon::new(icon).size(SMALL_ICON))
                .tab_stop(is_selected)
                .accessibility_label(label)
        };
        let entry = row.id().to_owned();
        let go = action("go-here", IconName::CornerDownRight, "Go here")
            .tooltip(why.unwrap_or(if is_current { "Already here" } else { "Go here" }))
            .disabled(self.is_off() || is_current)
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.go_here(&entry, window, cx);
            }));
        let entry = row.id().to_owned();
        let fork = (row.kind == RowKind::User).then(|| {
            action("fork", IconName::GitFork, "Fork from here")
                .tooltip(why.unwrap_or("Fork from here"))
                .disabled(self.is_off())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.fork(&entry, window, cx);
                }))
        });
        h_flex().child(go).children(fork)
    }

    /// The time of the row, and in its place what can be done with it while it is selected or under the pointer. The
    /// room is as wide as either, so the text stays as it is.
    fn render_end(
        &mut self,
        ix: usize,
        is_selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let row = &self.tree.rows()[ix];
        let (at, actions) = (row.at(), if row.kind == RowKind::User { 2. } else { 1. });
        let time = relative_time(at, now_ms());
        self.times.push((at, time.clone()));
        let swap = |shown: Div, hidden: Div| {
            let shown = shown.when(!is_selected, |el| el.group_hover(GROUP, |style| style.invisible()));
            let hidden = hidden.when(!is_selected, |el| el.invisible().group_hover(GROUP, |el| el.visible()));
            (shown.when(is_selected, |el| el.invisible()), hidden)
        };
        let time = div().text_size(px(11.)).text_color(Look::of(cx).muted).child(time);
        let (time, buttons) = swap(time, self.render_actions(ix, is_selected, cx));
        h_flex()
            .relative()
            .flex_none()
            .h_full()
            .justify_end()
            .min_w(ACTION * actions)
            .child(time)
            .child(buttons.absolute().right_0())
    }

    /// The row at a place among those shown.
    pub(super) fn render_row(
        &mut self,
        place: usize,
        skipped: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        #[cfg(test)]
        crate::views::renders::count(&crate::views::renders::TREE_ROWS);
        let ix = self.shown[place];
        let is_selected = self.selected == Some(place);
        let end = self.render_end(ix, is_selected, cx);
        let look = Look::of(cx);
        let theme = cx.theme();
        let row = &self.tree.rows()[ix];
        let is_current = self.tree.current() == Some(ix);
        let is_collapsed = row.is_branch_point() && self.is_collapsed(row.id(), cx);
        let has_ring = is_selected && self.focus.is_focused(window) && window.last_input_was_keyboard();
        let text = visible(row.text().to_owned());
        let hidden = is_collapsed.then(|| format!("{} branches hidden", row.children));
        let mut label = vec![&*text];
        label.extend(hidden.as_deref());
        label.extend(is_current.then_some("current"));
        let label = label.join(", ");
        let icon = match row.kind {
            RowKind::User => IconName::User,
            RowKind::Assistant => IconName::Bot,
            RowKind::Compaction => IconName::Shrink,
            RowKind::BranchSummary => IconName::GitMerge,
        };
        let is_marker = matches!(row.kind, RowKind::Compaction | RowKind::BranchSummary);
        let is_lit = row.kind == RowKind::User && row.on_path;
        let tint = |strength| theme.primary.opacity(strength);
        let (background, hover) = match (is_current, is_selected) {
            (true, true) => (tint(0.15), tint(0.15)),
            (true, false) => (tint(0.08), tint(0.08)),
            (false, true) => (look.chip, look.chip),
            (false, false) => (transparent_black(), look.fill),
        };
        let (radius, ring) = (theme.radius, theme.ring);
        let (primary, on_primary) = (theme.primary, theme.primary_foreground);
        let full = text.clone();
        let entry = row.id().to_owned();
        let content = h_flex()
            .id(SharedString::from(entry.clone()))
            .test_support()
            .role(Role::TreeItem)
            .aria_label(label)
            .aria_level(row.depth + usize::from(self.has_one_root()))
            .aria_selected(is_selected)
            .when(row.is_branch_point(), |el| el.aria_expanded(!is_collapsed))
            .when(is_selected, |el| el.aria_active_descendant())
            .group(GROUP)
            .relative()
            .size_full()
            .max_w(WIDTH)
            .mx_auto()
            .px_1()
            .gap_1p5()
            .rounded(radius)
            .bg(background)
            .hover(|el| el.bg(hover))
            .text_size(STEP)
            .text_color(if row.on_path { look.foreground } else { look.muted })
            .child(self.gutter(ix, is_collapsed, skipped).render())
            .child(self.render_toggle(ix, is_collapsed, cx))
            .child(Icon::new(icon).flex_none().size(SMALL_ICON).text_color(if is_lit {
                look.foreground
            } else {
                look.muted
            }))
            .child(
                div()
                    .id("text")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(is_marker, |el| el.italic().text_size(MICRO).text_color(look.muted))
                    .child(text)
                    .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx)),
            )
            .children(hidden.map(|hidden| {
                badge("hidden")
                    .border_1()
                    .border_color(look.hairline)
                    .text_color(look.muted)
                    .child(Icon::new(IconName::GitBranch).size(px(10.)))
                    .child(format!("+{}", row.children))
                    .tooltip(move |window, cx| Tooltip::new(hidden.clone()).build(window, cx))
            }))
            .when(is_current, |el| {
                el.child(
                    badge("current").bg(primary).text_color(on_primary).text_size(px(10.)).child("current"),
                )
            })
            .child(end)
            .when(has_ring, |el| {
                el.child(div().absolute().inset_0().rounded(radius).border_1().border_color(ring))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.focus.focus(window, cx);
                this.pick(&entry, cx);
            }));
        div().w_full().h(ROW).px_2().child(content).into_any_element()
    }

    /// Whether the first row is the root. Several roots hang from one that isn't shown.
    fn has_one_root(&self) -> bool {
        self.tree.rows().first().is_some_and(|row| row.depth == 0)
    }
}
