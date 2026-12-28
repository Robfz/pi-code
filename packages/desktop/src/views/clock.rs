//! Times counted in whole seconds, against the server's timestamps (ms since the epoch).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::*;

use crate::format;

pub fn now_ms() -> f64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |since| since.as_secs_f64() * 1000.);
    #[cfg(test)]
    let now = now + AHEAD.get();
    now
}

#[cfg(test)]
thread_local! {
    /// How many ms later it is in this test.
    pub static AHEAD: std::cell::Cell<f64> = const { std::cell::Cell::new(0.) };
}

/// Renders the view again when the time from or to `at` passes its next whole second. A view keeps
/// the task of its latest render.
pub fn next_second<V: 'static>(at: f64, cx: &mut Context<V>) -> Task<()> {
    let wait = Duration::from_secs_f64((1000. - (now_ms() - at).rem_euclid(1000.)) / 1000.);
    cx.spawn(async move |view, cx| {
        cx.background_executor().timer(wait).await;
        let _ = view.update(cx, |_, cx| cx.notify());
    })
}

/// Whole seconds left until `at`.
pub fn seconds_left(at: f64) -> u64 {
    ((at - now_ms()) / 1000.).ceil().max(0.) as u64
}

/// The time since `at`: "12s", "1m 4s".
pub fn elapsed(at: f64) -> SharedString {
    format::seconds(now_ms() - at).into()
}

/// The seconds left until `at`, behind a timer.
pub fn countdown(at: f64, cx: &App) -> impl IntoElement {
    let seconds = SharedString::from(format!("{}s", seconds_left(at)));
    h_flex()
        .id("countdown")
        .role(Role::Label)
        .aria_label(seconds.clone())
        .test_support()
        .flex_none()
        .gap_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(gpui_kit::assets::IconName::Timer).xsmall())
        .child(seconds)
}
