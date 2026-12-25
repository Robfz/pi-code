//! What is too tall for a row: it scrolls on its own, inside the transcript.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::*;

/// A wheel that turns again after this long begins anew.
const PAUSE: Duration = Duration::from_millis(150);

#[derive(IntoElement)]
pub struct ScrollBox {
    id: SharedString,
    max_height: Pixels,
    follows_end: bool,
    content: AnyElement,
    list: Option<(ListState, PassOn)>,
}

/// Scrolls what is around the box.
type PassOn = Rc<dyn Fn(Pixels, &mut App)>;

impl ScrollBox {
    pub fn new(id: SharedString, max_height: Pixels, content: impl IntoElement) -> Self {
        Self { id, max_height, follows_end: false, content: content.into_any_element(), list: None }
    }

    /// A box of this height, whose content fills it with a list that draws only what is in sight. Such a
    /// list takes the wheel wherever it finds it, so it never gets it: the box scrolls the list, and hands
    /// to `pass_on` what is for the transcript.
    pub fn of_list(
        id: SharedString,
        height: Pixels,
        list: ListState,
        content: impl IntoElement,
        pass_on: impl Fn(Pixels, &mut App) + 'static,
    ) -> Self {
        Self { list: Some((list, Rc::new(pass_on))), ..Self::new(id, height, content) }
    }

    /// Keeps the end in sight while the content grows, unless the reader scrolled away from it.
    pub fn follow_end(mut self, follows: bool) -> Self {
        self.follows_end = follows;
        self
    }
}

/// A turn of the wheel, or a swipe with what follows of it.
#[derive(Clone, Copy)]
struct Gesture {
    last: Instant,
    /// Whether it moves this box; None until it moves.
    is_ours: Option<bool>,
}

/// When a box last passed on a turn of the wheel: the boxes drawn after it weren't told.
struct PassedOn(Instant);

impl Global for PassedOn {}

#[derive(Default)]
struct State {
    scroll: ScrollHandle,
    gesture: Rc<Cell<Option<Gesture>>>,
}

/// What a box moves.
enum Moved {
    Area(ScrollHandle),
    List(ListState),
}

impl Moved {
    /// How far down it is, and can be.
    fn place(&self) -> (Pixels, Pixels) {
        match self {
            Self::Area(area) => (-area.offset().y, area.max_offset().y),
            Self::List(list) => (-list.scroll_px_offset_for_scrollbar().y, list.max_offset_for_scrollbar().y),
        }
    }

    fn move_to(&self, y: Pixels) {
        match self {
            Self::Area(area) => area.set_offset(point(area.offset().x, -y)),
            Self::List(list) => list.set_offset_from_scrollbar(point(px(0.), -y)),
        }
    }
}

impl RenderOnce for ScrollBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| State::default());
        let State { scroll, gesture } = state.read(cx);
        let (scroll, gesture) = (scroll.clone(), gesture.clone());
        // Its size is still what it was before the content grew.
        if self.follows_end && scroll.offset().y <= px(1.) - scroll.max_offset().y {
            scroll.scroll_to_bottom();
        }
        let (moved, pass_on) = match &self.list {
            Some((list, pass_on)) => (Moved::List(list.clone()), Some(pass_on.clone())),
            None => (Moved::Area(scroll.clone()), None),
        };
        let wheel = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let is_over = hitbox.should_handle_scroll(window);
                    let delta = event.delta.pixel_delta(window.line_height());
                    let is_vertical = delta.y.abs() > delta.x.abs();
                    if turn(event.touch_phase, delta, is_over, &moved, &gesture, cx) {
                        cx.stop_propagation();
                        cx.notify(view);
                    } else if let Some(pass_on) = pass_on.as_ref().filter(|_| is_over && is_vertical) {
                        cx.stop_propagation();
                        cx.set_global(PassedOn(cx.background_executor().now()));
                        pass_on(delta.y, cx);
                    }
                });
            },
        );
        let place = div().id(self.id).relative().child(wheel.absolute().inset_0());
        if self.list.is_some() {
            return place.child(div().h(self.max_height).child(self.content));
        }
        // Hidden, and not scrolled by the element itself: that would move the transcript as well.
        let area = div()
            .id("area")
            .max_h(self.max_height)
            .overflow_y_hidden()
            .track_scroll(&scroll)
            .child(self.content);
        place.child(area).vertical_scrollbar(&scroll)
    }
}

/// Moves the box by a turn of the wheel, and says whether it took it. As in a browser, a gesture belongs
/// to what it starts to move: the box doesn't stop the transcript when it passes under the pointer, and
/// the transcript doesn't go on when the box comes to its end.
fn turn(
    phase: TouchPhase,
    delta: Point<Pixels>,
    is_over: bool,
    moved: &Moved,
    gesture: &Cell<Option<Gesture>>,
    cx: &App,
) -> bool {
    let now = cx.background_executor().now();
    let goes_on = |last: Instant| phase != TouchPhase::Started && now.duration_since(last) < PAUSE;
    let mut is_ours = match cx.try_global::<PassedOn>() {
        Some(PassedOn(last)) if goes_on(*last) => Some(false),
        _ => gesture.get().filter(|gesture| goes_on(gesture.last)).and_then(|gesture| gesture.is_ours),
    };
    let (place, end) = moved.place();
    let y = (place - delta.y).clamp(px(0.), end);
    if is_ours.is_none() && delta != Point::default() {
        is_ours = Some(delta.y.abs() > delta.x.abs() && y != place && is_over);
    }
    gesture.set(Some(Gesture { last: now, is_ours }));
    let is_ours = is_ours == Some(true);
    if is_ours {
        moved.move_to(y);
    }
    is_ours
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::v_flex;
    use gpui_kit::{
        Context, IntoElement, ParentElement as _, Pixels, Render, ScrollDelta, ScrollEvent, Styled as _,
        TestAppContext, Window, canvas, div, point, px,
    };

    use super::ScrollBox;

    /// A box of 100px, whose content says where it is.
    struct Growing {
        height: f32,
        top: Pixels,
    }

    impl Render for Growing {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let this = cx.entity();
            let probe = canvas(
                move |bounds, _, cx| this.update(cx, |this, _| this.top = bounds.top()),
                |_, _, _, _| (),
            );
            let content = div().h(px(self.height)).child(probe.size_full());
            v_flex().w(px(200.)).child(ScrollBox::new("box".into(), px(100.), content).follow_end(true))
        }
    }

    #[gpui::test]
    fn the_end_is_followed_until_the_reader_scrolls_away_and_from_when_they_are_back(
        cx: &mut TestAppContext,
    ) {
        cx.update(gpui_kit::init);
        let (view, cx) = cx.add_window_view(|_, _| Growing { height: 50., top: px(0.) });
        let mut grown = |height: f32, wheel: f32| {
            if wheel != 0. {
                cx.update(|window, cx| {
                    let delta = ScrollDelta::Pixels(point(px(0.), px(wheel)));
                    let event =
                        ScrollEvent { position: point(px(50.), px(50.)), delta, ..Default::default() };
                    window.dispatch_event(gpui_kit::PlatformInput::Scroll(event), cx);
                });
            }
            view.update(cx, |view, cx| {
                view.height = height;
                cx.notify();
            });
            cx.update(|window, cx| drop(window.draw(cx)));
            f32::from(view.read_with(cx, |view, _| view.top))
        };
        assert_eq!(grown(80., 0.), 0.);
        assert_eq!(grown(150., 0.), -50.);
        assert_eq!(grown(300., 0.), -200.);
        // Scrolled away, it stays where it is.
        assert_eq!(grown(400., 30.), -170.);
        assert_eq!(grown(500., 0.), -170.);
        // At the end again.
        assert_eq!(grown(600., -1000.), -500.);
    }
}
