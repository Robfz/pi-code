//! Where the lines of the views last drawn are, for tests that point at them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{Bounds, Pixels, Point, SharedString, point, px};

use super::picking::Area;
use super::{Layout, LineSelection, Lines, Side};

thread_local! {
    static DRAWN: RefCell<HashMap<SharedString, Area>> = RefCell::default();
    static MARKED: RefCell<HashMap<SharedString, Option<LineSelection>>> = RefCell::default();
}

pub(super) fn drawn(
    id: &SharedString,
    lines: &Rc<Lines>,
    layout: &Rc<Layout>,
    bounds: Bounds<Pixels>,
    sight: Bounds<Pixels>,
    marked: Option<LineSelection>,
) {
    MARKED.with_borrow_mut(|all| all.insert(id.clone(), marked));
    let area = Area { lines: lines.clone(), layout: layout.clone(), bounds, sight };
    DRAWN.with_borrow_mut(|drawn| drawn.insert(id.clone(), area));
}

/// Where the number of a line is in the view whose id ends with `id`, such as the path of a file. None while
/// it is out of sight. A view that isn't drawn any more has its lines where they were.
pub fn number(id: &str, side: Side, number: u32) -> Option<Point<Pixels>> {
    find(id, |area| {
        let has_number = |line: &usize| area.lines.numbers(*line)[side as usize] == Some(number);
        let line = (0..area.lines.len()).find(has_number)?;
        let row = &area.layout.rows[area.layout.rows.partition_point(|row| row.line < line)];
        let place = area.bounds.origin + point(px(16.), row.top + area.layout.line_height / 2.);
        area.sight.contains(&place).then_some(place)
    })
}

/// Where the text of a line starts.
pub fn text(id: &str, side: Side, line: u32) -> Option<Point<Pixels>> {
    let place = number(id, side, line)?;
    find(id, |area| Some(point(area.bounds.left() + area.layout.text.start + px(1.), place.y)))
}

/// The lines picked last.
pub fn picked(id: &str) -> Option<LineSelection> {
    find(id, |area| area.lines.picked.get())
}

/// The lines marked in the view with this id.
pub fn marked(id: &str) -> Option<LineSelection> {
    MARKED.with_borrow(|marked| marked.get(id).copied().flatten())
}

fn find<T>(id: &str, read: impl Fn(&Area) -> Option<T>) -> Option<T> {
    DRAWN.with_borrow(|drawn| {
        drawn.iter().find(|(other, _)| other.ends_with(id)).and_then(|(_, area)| read(area))
    })
}
