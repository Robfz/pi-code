//! The review pane beside the conversation. What its tabs have in common is here, and what their tests
//! point at the lines with.

mod changes;
mod expansion;
mod files;
mod flows;
mod lines;
mod panels;
mod prs;
mod references;
mod stack;

use gpui_kit::{App, Pixels, Point, ScrollDelta, ScrollEvent, Window, point, px, size};

use super::transcript::draw;
use super::*;
use crate::review::Tab;
use crate::views::lines::Side;
use crate::views::lines::testing;

/// Opens a conversation of a `review` fixture with its pane on `tab`, drawn once everything is read.
pub fn open_review<'a>(
    harness: &Harness,
    tab: Tab,
    cx: &'a mut TestAppContext,
) -> (Entity<Store>, &'a mut VisualTestContext) {
    let (store, cx) = open_window(harness, cx);
    let id = harness.conversations[0].id();
    harness.wait_for(id, |s| s.git_status.status().is_some());
    cx.simulate_resize(size(px(1200.), px(800.)));
    select(&store, cx, id);
    open_pane(&store, cx, tab);
    (store, cx)
}

pub fn open_pane(store: &Entity<Store>, cx: &mut VisualTestContext, tab: Tab) {
    store.update(cx, |store, cx| {
        let agent = store.conversation.as_ref().unwrap().agent_id.clone();
        store.review.update(cx, |review, cx| review.open_pane(&agent, Some(tab), cx));
    });
    settle(cx);
}

/// Waits until the tab has read what it shows.
#[track_caller]
pub fn settle(cx: &mut VisualTestContext) {
    // The button that says so takes no click meanwhile.
    wait(cx, |cx| shows(cx, "Close pane") && !shows(cx, "Loading") && !is_reading(cx));
}

fn is_reading(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.find("refresh-review").disabled() == Some(true))
}

/// Presses the Refresh button, and waits until everything is read again.
#[track_caller]
pub fn refresh(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.click("refresh-review", cx));
    settle(cx);
}

/// Where the number of a line is in the lines of the file `path`, which has to be in sight.
#[track_caller]
pub fn number(cx: &mut VisualTestContext, path: &str, side: Side, line: u32) -> Point<Pixels> {
    draw(cx);
    testing::number(path, side, line).expect("the line is in sight")
}

/// Picks lines by dragging from one number to another, or by a click on one.
#[track_caller]
pub fn pick(cx: &mut VisualTestContext, path: &str, side: Side, from: u32, to: u32) {
    let (start, end) = (number(cx, path, side, from), number(cx, path, side, to));
    if from == to {
        cx.simulate_click(start, Default::default());
    } else {
        cx.update(|window, cx| window.drag(start, end, cx));
    }
    cx.run_until_parked();
}

/// Where what goes by this name is on screen: the last of several.
#[track_caller]
pub fn place_of(cx: &mut VisualTestContext, label: &str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let found = window.find_all_by_label(label);
        found.iter().rfind(|element| element.visible()).expect("it is on screen").bounds()
    })
}

#[track_caller]
pub fn click_label(cx: &mut VisualTestContext, label: &str) {
    let place = place_of(cx, label).center();
    cx.simulate_click(place, Default::default());
    cx.run_until_parked();
}

/// Scrolls the Changes tab, or that of a pull request, to a file by its name in the list: "Modified a.ts".
#[track_caller]
pub fn go_to(cx: &mut VisualTestContext, file: &str) {
    scroll_pane(cx, -1e6);
    click_label(cx, &format!("Go to {file}"));
}

/// Turns the wheel over the pane, down by `distance`.
pub fn scroll_pane(cx: &mut VisualTestContext, distance: f32) {
    cx.update(|window, cx| {
        let place = window.find("review-pane").bounds().center();
        scroll(window, cx, place, distance);
    });
}

fn scroll(window: &mut Window, cx: &mut App, place: Point<Pixels>, distance: f32) {
    let delta = ScrollDelta::Pixels(point(px(0.), px(-distance)));
    let turn = ScrollEvent { position: place, delta, ..Default::default() };
    window.dispatch_event(gpui_kit::PlatformInput::Scroll(turn), cx);
    window.render_frame(cx);
}
