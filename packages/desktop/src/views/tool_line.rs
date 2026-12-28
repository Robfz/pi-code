//! The step line of a tool call: `icon` verb target meta … duration.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::paths::{cwd_relative, split_path};

use super::clock::elapsed;
use super::look::Look;
use super::panels::main_width;
use super::step_line::StepLine;
use crate::format;
use crate::tools::{Body, Target, Tone, ToolCall, renderer};
use crate::visible::visible;

/// Narrower, the conversation has no room for directories.
const WIDE: Pixels = px(744.);
/// The longest text that a line never cuts, in bytes.
const SHORT: usize = 16;

/// The call's line, in the body or as the head of a row. While the call runs, it shows the working dots,
/// and the row has to be drawn every second: that of a running call is.
pub fn tool_line(id: SharedString, call: &ToolCall, body: &Body, window: &Window, cx: &App) -> StepLine {
    let look = Look::of(cx);
    let label = renderer(&call.name).label(call);
    let verb = visible(label.verb);
    let active = call.status.is_active();
    let own_color = (label.tone == Tone::Ultraspawn).then_some(look.ultraspawn);
    let meta: Vec<SharedString> = label.meta.into_iter().chain(call.error()).collect();
    let meta = visible(meta.join(" · "));
    let target = label.target.map(|target| target_parts(target, &call.cwd));

    let words = [Some(verb.clone()), target.as_ref().map(Parts::text), Some(meta.clone())];
    let name = words.into_iter().flatten().filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let verb_color = match () {
        () if call.has_failed() => look.error_text,
        () if own_color.is_some() => look.ultraspawn,
        () if active => look.foreground,
        () => look.subtle,
    };
    let duration = call.duration_ms.map(|ms| format::duration(ms).into());
    let duration = duration.or_else(|| call.started_at.filter(|_| active).map(elapsed));
    let line = StepLine::new(id, name).tail(duration);
    let line = match own_color {
        _ if call.has_failed() => line.colored_icon(IconName::CircleAlert, look.error),
        Some(color) => line.colored_icon(label.icon, color),
        None if active => line.working(body.working_since(cx)),
        None => line.icon(label.icon),
    };
    line.child(div().flex_none().font_weight(FontWeight::MEDIUM).text_color(verb_color).child(verb))
        .children(target.map(|target| {
            let target = target.render(own_color, main_width(window, cx) >= WIDE, &look);
            // An error is often longer than the line, and would leave nothing of what it is about.
            if call.has_failed() { target.flex_none().max_w(relative(0.5)) } else { target }
        }))
        .when(!meta.is_empty(), |line| {
            let color = own_color.unwrap_or(look.muted);
            let meta = div().text_color(color).child(meta);
            line.child(if call.has_failed() { meta.min_w_0().truncate() } else { meta.flex_none() })
        })
}

/// A target as it is shown.
struct Parts {
    main: SharedString,
    /// The directory of a path, or where a command runs.
    dir: Option<SharedString>,
    is_code: bool,
    is_path: bool,
}

fn target_parts(target: Target, cwd: &str) -> Parts {
    let parts = |main: String, dir: Option<&str>, is_code, is_path| {
        let dir = dir.filter(|dir| !dir.is_empty()).map(|dir| visible(dir.to_owned()));
        Parts { main: visible(main), dir, is_code, is_path }
    };
    match target {
        Target::Path(path) => {
            let (name, dir) = split_path(cwd_relative(&path, cwd));
            parts(name.to_owned(), Some(dir), false, true)
        }
        Target::Code { text, dir } => {
            let dir = dir.as_deref().map(|dir| if dir.len() > 1 { dir.trim_end_matches('/') } else { dir });
            let elsewhere = dir.filter(|dir| *dir != "." && *dir != cwd.trim_end_matches('/'));
            parts(text, elsewhere.map(|dir| cwd_relative(dir, cwd)), true, false)
        }
        Target::Text(text) => parts(text, None, false, false),
    }
}

impl Parts {
    fn text(&self) -> SharedString {
        self.main.clone()
    }

    fn render(self, color: Option<Hsla>, is_wide: bool, look: &Look) -> Div {
        let main = div().text_color(color.unwrap_or(if self.is_code { look.muted } else { look.subtle }));
        let main = if self.is_code { look.mono(main) } else { main };
        // A name or a count stays whole beside a long error.
        let is_whole = self.is_path || !self.is_code && self.main.len() <= SHORT;
        let main = if is_whole { main.flex_none() } else { main.min_w_0().truncate() }.child(self.main);
        let dir = self.dir.filter(|_| is_wide || !self.is_path);
        let dir = dir.map(|dir| div().min_w_0().truncate().text_color(look.faint).child(dir));
        let Some(dir) = dir else { return main };
        let row = div().flex().min_w_0().items_baseline().gap_1p5().overflow_hidden();
        if self.is_path { row.child(main).child(dir) } else { row.child(dir).child(main) }
    }
}
