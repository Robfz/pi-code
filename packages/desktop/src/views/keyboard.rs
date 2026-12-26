//! The keyboard shortcuts of the window: `keymap::Leader` gets every key before anything else does, and a pill
//! shows that the leader was pressed, or why the key after it did nothing. Escape and Enter count once, however
//! long they are held.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::base::{GlobalState, TOP_PRIORITY};
use gpui_kit::component::dialog::{Dialog, DialogId};
use gpui_kit::component::input::AnyInputState;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex};
use gpui_kit::*;

use super::palette::Palette;
use crate::commands::{self, LEADER};
use crate::keymap::{Leader, Notice, Overlay, Press, Reaction};
use crate::macos;
use crate::store::Store;

pub struct Keyboard {
    leader: Leader,
    sign: Option<Sign>,
    /// Takes a notice away in time.
    expiry: Task<()>,
    _keys: Subscription,
}

/// What the pill says.
enum Sign {
    Pending,
    Notice(Notice),
}

impl Keyboard {
    /// How long a notice shows.
    pub const NOTICE_TIME: Duration = Duration::from_millis(1500);

    pub fn new(_store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                let reaction = this.leader.blur();
                this.show(&reaction, cx);
            }
        })
        .detach();
        let (this, own_window) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own_window
                && let Some(this) = this.upgrade()
            {
                intercept(&this, &event.keystroke, window, cx);
            }
        });
        Self { leader: Leader::default(), sign: None, expiry: Task::ready(()), _keys: keys }
    }

    fn show(&mut self, reaction: &Reaction, cx: &mut Context<Self>) {
        let sign = match reaction {
            Reaction::Pass | Reaction::Swallow => return,
            Reaction::Pending => Some(Sign::Pending),
            Reaction::Notice(notice) => Some(Sign::Notice(notice.clone())),
            Reaction::Dropped | Reaction::Cancelled { .. } | Reaction::Run(_) => None,
        };
        if sign.is_none() && self.sign.is_none() {
            return;
        }
        self.expiry = match sign {
            Some(Sign::Notice(_)) => cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Self::NOTICE_TIME).await;
                let _ = this.update(cx, |this, cx| {
                    this.sign = None;
                    cx.notify();
                });
            }),
            _ => Task::ready(()),
        };
        self.sign = sign;
        cx.notify();
    }
}

/// Gives a key to the leader, does what comes of it, and keeps it from the window if it was for the leader.
/// gpui then takes the key as handled, so macOS types nothing for it either.
fn intercept(this: &Entity<Keyboard>, keystroke: &Keystroke, window: &mut Window, cx: &mut App) {
    let (physical, is_held) =
        macos::pressed_key().map_or((None, false), |(physical, is_held)| (Some(physical), is_held));
    let is_composing = is_composing(window, cx);
    if is_held && !is_composing && acts_once(keystroke, window, cx) {
        return cx.stop_propagation();
    }
    let press = Press { keystroke, physical, is_held, is_composing };
    let overlay = overlay(window, cx);
    let reaction = this.update(cx, |this, cx| {
        let reaction = this.leader.press(&press, overlay);
        this.show(&reaction, cx);
        reaction
    });
    match reaction {
        Reaction::Run(command) => commands::run(command, window, cx),
        Reaction::Cancelled { closes_palette: true } => {
            OnlyDialog::<Palette>::close(window, cx);
        }
        _ => {}
    }
    if reaction.is_swallowed() {
        cx.stop_propagation();
    }
}

/// Whether nothing comes of the key's repeats. What Escape or Enter did when it was pressed can have moved the
/// focus, and there the one would stop a run or cancel a question, and the other send or confirm. Only ⇧Enter goes
/// on, in a text of several lines, where it breaks the line. The event of gpui doesn't tell the repeats of keys
/// that macOS gives to the text field first, such as Escape, so this can't be left to who gets them.
fn acts_once(keystroke: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
    match &*keystroke.key {
        "escape" => true,
        "enter" => {
            let breaks_line = keystroke.modifiers == Modifiers::shift()
                && matches!(window.focused_input(cx), Some(AnyInputState::Textarea(_)));
            !breaks_line
        }
        _ => false,
    }
}

/// Whether an input method is at work in the text field that has the focus.
fn is_composing(window: &mut Window, cx: &mut App) -> bool {
    match window.focused_input(cx) {
        Some(AnyInputState::Input(input)) => input.read(cx).is_composing(),
        Some(AnyInputState::Textarea(input)) => input.read(cx).is_composing(),
        Some(AnyInputState::Editor(input)) => input.read(cx).is_composing(),
        Some(AnyInputState::Otp(_)) | None => false,
    }
}

/// What is open over the window. The kit counts its open popovers and menus as a deferred context.
fn overlay(window: &mut Window, cx: &mut App) -> Overlay {
    if GlobalState::is_in_deferred_context(cx) {
        Overlay::Other
    } else if OnlyDialog::<Palette>::is_on_top(window, cx) {
        Overlay::Palette
    } else if window.has_active_dialog(cx) || window.has_active_sheet(cx) {
        Overlay::Other
    } else {
        Overlay::None
    }
}

/// A dialog with the view `V`, of which there is one at a time: what opens it closes it too.
pub(super) struct OnlyDialog<V> {
    id: DialogId,
    /// The dialog holds it, so it is gone with it, however that was closed.
    view: WeakEntity<V>,
    focus: FocusHandle,
}

impl<V: 'static> Global for OnlyDialog<V> {}

impl<V: Render> OnlyDialog<V> {
    /// Opens the dialog, or closes the one there is.
    pub fn toggle(
        window: &mut Window,
        cx: &mut App,
        view: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
        build: impl Fn(Dialog, &Entity<V>, &mut Window, &mut App) -> Dialog + 'static,
    ) {
        if Self::close(window, cx) {
            return;
        }
        let view = view(window, cx);
        let weak = view.downgrade();
        let id = window.open_dialog(cx, move |dialog, window, cx| {
            build(dialog, &view, window, cx).on_close(|_, _, cx| Self::forget(cx))
        });
        // The dialog has it from the start.
        if let Some(focus) = window.focused(cx) {
            cx.set_global(Self { id, view: weak, focus });
        }
    }

    /// Closes it. Returns whether it was open.
    pub fn close(window: &mut Window, cx: &mut App) -> bool {
        let Some(id) = Self::open(cx).map(|open| open.id) else { return false };
        Self::forget(cx);
        window.close_dialog_by_id(id, cx);
        true
    }

    fn open(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>().filter(|open| open.view.upgrade().is_some())
    }

    /// It is closing: it is on screen for a moment more.
    fn forget(cx: &mut App) {
        if cx.has_global::<Self>() {
            cx.remove_global::<Self>();
        }
    }

    /// Whether it is open without another dialog over it, which would have the focus.
    fn is_on_top(window: &Window, cx: &App) -> bool {
        Self::open(cx).is_some_and(|open| open.focus.contains_focused(window, cx))
    }
}

impl Render for Keyboard {
    /// Over the window, in a place of its own. It has nothing to click, so clicks go through it.
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        RENDERS.set(RENDERS.get() + 1);
        let Some(sign) = &self.sign else { return Empty.into_any_element() };
        let theme = cx.theme();
        let pill = h_flex()
            .id("shortcut-sign")
            .role(Role::Status)
            .test_support()
            .absolute()
            .bottom_4()
            .right_4()
            .gap_1p5()
            .px_3()
            .py_2()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.input)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .text_sm()
            .shadow_md()
            .child(Kbd::label(LEADER));
        let pill = match sign {
            Sign::Pending => pill
                .aria_label(format!("{LEADER} … Esc to cancel"))
                .child("…")
                .child(Kbd::label("Esc"))
                .child("to cancel")
                .child(refuse_text()),
            Sign::Notice(notice) => pill
                .aria_label(notice.label())
                .child(Kbd::label(notice.key.clone()))
                .child(notice.text().trim_start()),
        };
        deferred(pill).with_priority(TOP_PRIORITY).into_any_element()
    }
}

/// Takes the place of the text field that has the focus while the leader waits for its key. With an input
/// method such as Japanese or Chinese, gpui gives a plain key to the method first if the field takes text, and
/// `⌘K` and then `b` would begin to compose in the composer.
fn refuse_text() -> impl IntoElement {
    let paint = |_, (), window: &mut Window, cx: &mut App| {
        if let Some(focus) = window.focused(cx) {
            // The last one painted is the one that counts.
            window.handle_input(&focus, NoText, cx);
        }
    };
    canvas(|_, _, _| (), paint).absolute().size_0()
}

struct NoText;

impl InputHandler for NoText {
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut App) -> Option<UTF16Selection> {
        None
    }

    fn marked_text_range(&mut self, _: &mut Window, _: &mut App) -> Option<Range<usize>> {
        None
    }

    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        None
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, _: &str, _: &mut Window, _: &mut App) {}

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut App) {}

    fn bounds_for_range(&mut self, _: Range<usize>, _: &mut Window, _: &mut App) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut App) -> Option<usize> {
        None
    }

    fn accepts_text_input(&mut self, _: &mut Window, _: &mut App) -> bool {
        false
    }
}

#[cfg(test)]
thread_local! {
    static RENDERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
impl Keyboard {
    /// How often the window was drawn in this test.
    pub fn renders() -> usize {
        RENDERS.get()
    }
}
