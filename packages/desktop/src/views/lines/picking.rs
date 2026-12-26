//! Picking lines by their numbers: a click picks one, a drag a range on the side of the line it starts at.
//! While the pointer is over a line that can be picked, a button is beside its number.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::AutoScroll;
use gpui_kit::*;

use super::{Layout, Lines};
use crate::views::look::Look;

/// A side of a change. Lines of a file as it is are on the new one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Side {
    Old,
    New,
}

/// Lines by their numbers on a side, both ends included.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LineSelection {
    pub side: Side,
    pub start: u32,
    pub end: u32,
}

impl LineSelection {
    /// From one line to another, whichever comes first.
    fn between(side: Side, a: u32, b: u32) -> Self {
        Self { side, start: a.min(b), end: a.max(b) }
    }

    /// Whether a line with these numbers is in it.
    pub fn contains(&self, numbers: [Option<u32>; 2]) -> bool {
        numbers[self.side as usize].is_some_and(|number| (self.start..=self.end).contains(&number))
    }
}

/// The pointer moves this far before a press becomes a drag, which scrolls near the edges.
const DRAG: Pixels = px(4.);
/// Keeps the turns of the wheel that a drag makes inside what they scroll.
const INSIDE: Pixels = px(1.);
const BUTTON: Pixels = px(18.);
const BUTTON_ICON: Pixels = px(12.);

struct Drag {
    side: Side,
    /// The line it started at, and the one it is at.
    from: u32,
    to: u32,
    pressed_at: Point<Pixels>,
    pointer: Point<Pixels>,
    has_moved: bool,
}

/// What a view keeps from frame to frame of the pointer.
#[derive(Default)]
pub struct Picking {
    /// The line it is over.
    hovered: Option<usize>,
    /// Whether a button is down, for this or anything else.
    is_pressed: bool,
    drag: Option<Drag>,
    auto_scroll: AutoScroll,
}

/// Where the lines are in the window, as last drawn.
#[derive(Clone)]
pub struct Area {
    pub lines: Rc<Lines>,
    pub(super) layout: Rc<Layout>,
    pub bounds: Bounds<Pixels>,
    /// What of the window can show them.
    pub sight: Bounds<Pixels>,
}

impl Area {
    /// The line at this height, or the one above a strip.
    fn line_near(&self, y: Pixels) -> Option<usize> {
        let sight = self.bounds.intersect(&self.sight);
        let y = y.clamp(sight.top(), (sight.bottom() - INSIDE).max(sight.top())) - self.bounds.top();
        let rows = &self.layout.rows;
        rows.get(rows.partition_point(|row| row.top <= y).saturating_sub(1)).map(|row| row.line)
    }

    /// The line at a place, unless that is on a strip or the line has no number.
    fn line_at(&self, place: Point<Pixels>) -> Option<usize> {
        let y = place.y - self.bounds.top();
        let rows = &self.layout.rows;
        let row = &rows[rows.partition_point(|row| row.top <= y).checked_sub(1)?];
        let is_on_it = y < row.top + self.layout.line_height;
        (is_on_it && self.lines.numbers(row.line) != [None, None]).then_some(row.line)
    }

    /// The number, on a side, of the line at this height. One that has none there gives way to the next
    /// towards the line numbered `from`.
    fn number_near(&self, y: Pixels, side: Side, from: u32) -> Option<u32> {
        let ix = self.line_near(y)?;
        let number = |ix: usize| self.lines.numbers(ix)[side as usize];
        let above = (0..=ix).rev().find_map(number).filter(|number| *number >= from);
        above.or_else(|| (ix..self.lines.len()).find_map(number).filter(|number| *number <= from))
    }
}

impl Picking {
    /// The lines being dragged over.
    pub fn dragged(&self) -> Option<LineSelection> {
        self.drag.as_ref().map(|drag| LineSelection::between(drag.side, drag.from, drag.to))
    }

    /// The line to show the button at.
    pub fn hovered(&self) -> Option<usize> {
        self.hovered.filter(|_| !self.is_pressed)
    }

    fn hover(&mut self, line: Option<usize>, cx: &mut Context<Self>) {
        if self.hovered != line {
            self.hovered = line;
            cx.notify();
        }
    }

    fn press(&mut self, area: &Area, place: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some([old, new]) = area.line_at(place).map(|ix| area.lines.numbers(ix)) else { return false };
        let side = if new.is_some() { Side::New } else { Side::Old };
        let Some(from) = new.or(old) else { return false };
        self.drag = Some(Drag { side, from, to: from, pressed_at: place, pointer: place, has_moved: false });
        area.lines.picked.set(None);
        cx.notify();
        true
    }

    fn drag_to(&mut self, area: &Area, place: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        drag.pointer = place;
        drag.has_moved |= (place.y - drag.pressed_at.y).abs() > DRAG;
        if self.follow(area, window, cx) {
            cx.notify();
        }
    }

    /// Brings the drag up to where the pointer is over the lines, which can have moved under it, and scrolls
    /// them while it is at an edge that there is more behind. Returns whether other lines are dragged over.
    fn follow(&mut self, area: &Area, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(drag) = self.drag.as_mut().filter(|drag| drag.has_moved) else { return false };
        let to = area.number_near(drag.pointer.y, drag.side, drag.from).unwrap_or(drag.to);
        let has_changed = std::mem::replace(&mut drag.to, to) != to;
        let (bounds, sight) = (area.bounds, area.sight);
        let has_more = |delta: &Pixels| match *delta > px(0.) {
            true => bounds.bottom() > sight.bottom(),
            false => bounds.top() < sight.top(),
        };
        let delta = AutoScroll::compute_delta(drag.pointer.y, sight).filter(has_more);
        // As a turn of the wheel, so that whatever the lines are in scrolls as it does for one.
        let inside = |at: Pixels, start: Pixels, end: Pixels| at.min(end - INSIDE).max(start + INSIDE);
        let position = point(
            inside(drag.pointer.x, sight.left(), sight.right()),
            inside(drag.pointer.y, sight.top(), sight.bottom()),
        );
        self.auto_scroll.last_drag_position = Some(position);
        let window = window.window_handle();
        self.auto_scroll.set(delta, cx, move |delta, this, cx| {
            let Some(position) = this.auto_scroll.last_drag_position else { return };
            cx.defer(move |cx| {
                let delta = ScrollDelta::Pixels(point(px(0.), -delta));
                let turn = ScrollEvent { position, delta, ..Default::default() };
                let _ = window.update(cx, |_, window, cx| {
                    window.dispatch_event(PlatformInput::Scroll(turn), cx);
                });
            });
        });
        has_changed
    }

    /// Ends the drag, and returns what it picked.
    fn release(&mut self, cx: &mut Context<Self>) -> Option<LineSelection> {
        let picked = self.dragged()?;
        self.drag = None;
        self.auto_scroll.stop();
        cx.notify();
        Some(picked)
    }
}

pub type OnPick = Rc<dyn Fn(LineSelection, &mut Window, &mut App)>;

/// Brings the state up to where the lines are in this frame, and listens to the pointer until the next one.
/// `numbers` is where a press picks.
pub fn listen(
    picking: &Entity<Picking>,
    area: Area,
    hitbox: &Hitbox,
    numbers: &Hitbox,
    on_pick: OnPick,
    window: &mut Window,
    cx: &mut App,
) {
    window.set_cursor_style(CursorStyle::PointingHand, numbers);
    let over = hitbox.is_hovered(window).then(|| area.line_at(window.mouse_position())).flatten();
    picking.update(cx, |this, cx| {
        this.hovered = over;
        this.follow(&area, window, cx);
    });

    window.on_mouse_event({
        let (picking, area, numbers) = (picking.downgrade(), area.clone(), numbers.clone());
        move |event: &MouseDownEvent, phase, window, cx| {
            let _ = picking.update(cx, |this, cx| {
                if phase.capture() {
                    this.is_pressed = true;
                } else if event.button == MouseButton::Left
                    && numbers.is_hovered(window)
                    && this.press(&area, event.position, cx)
                {
                    // Else the window begins to select text.
                    cx.stop_propagation();
                }
            });
        }
    });
    window.on_mouse_event({
        let (picking, area, hitbox) = (picking.downgrade(), area.clone(), hitbox.clone());
        move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            let over = hitbox.is_hovered(window).then(|| area.line_at(event.position)).flatten();
            let _ = picking.update(cx, |this, cx| {
                this.is_pressed = event.pressed_button.is_some();
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_to(&area, event.position, window, cx);
                } else {
                    // It was released where the window wasn't told.
                    this.release(cx);
                }
                this.hover(over.filter(|_| !this.is_pressed), cx);
            });
        }
    });
    window.on_mouse_event({
        let picking = picking.downgrade();
        move |event: &MouseUpEvent, phase, window, cx| {
            if !phase.capture() || event.button != MouseButton::Left {
                return;
            }
            let picked = picking.update(cx, |this, cx| {
                this.is_pressed = false;
                this.release(cx)
            });
            if let Ok(Some(picked)) = picked {
                area.lines.picked.set(Some(picked));
                on_pick(picked, window, cx);
            }
        }
    });
}

/// The button of the line whose first row is at `top`, over the end of its number at `right`.
pub fn paint_button(right: Pixels, top: Pixels, height: Pixels, look: &Look, window: &mut Window, cx: &App) {
    let origin = window.pixel_snap_point(point(right - BUTTON, top + (height - BUTTON) / 2.));
    let button = Bounds::new(origin, size(BUTTON, BUTTON));
    window.paint_quad(fill(button, look.link).corner_radii(px(5.)));
    let icon = button.inset((BUTTON - BUTTON_ICON) / 2.);
    let path = IconName::MessageSquarePlus.path();
    // Without the icon the button still says where a click picks.
    let _ = window.paint_svg(icon, path, None, TransformationMatrix::unit(), white(), cx);
}
