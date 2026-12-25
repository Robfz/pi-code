//! The step line: the transcript's one-line row, and the working dots.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::clock::now_ms;
use super::look::{ICON, INSET, LEAD_GAP, Look, META, ROW, STEP, STEP_LINE};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What is in a step line's icon column.
enum Lead {
    None,
    Icon(IconName, Option<Hsla>),
    /// The working dots of a run that started then.
    Dots(f64),
}

/// The transcript's one-line row: an icon, a label cut to the width, then on the right a tail and,
/// when it opens, a chevron.
#[derive(IntoElement)]
pub struct StepLine {
    id: SharedString,
    /// What a screen reader says.
    name: SharedString,
    lead: Lead,
    label: Vec<AnyElement>,
    tail: Option<SharedString>,
    toggle: Option<(bool, ClickHandler)>,
    nested: bool,
    role: Role,
}

impl StepLine {
    pub fn new(id: SharedString, name: impl Into<SharedString>) -> Self {
        Self {
            id,
            name: name.into(),
            lead: Lead::None,
            label: Vec::new(),
            tail: None,
            toggle: None,
            nested: false,
            role: Role::Label,
        }
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.lead = Lead::Icon(icon, None);
        self
    }

    pub fn colored_icon(mut self, icon: IconName, color: Hsla) -> Self {
        self.lead = Lead::Icon(icon, Some(color));
        self
    }

    /// The working dots instead of an icon. The view has to be drawn every second (`next_second`).
    pub fn working(mut self, since: f64) -> Self {
        self.lead = Lead::Dots(since);
        self
    }

    /// A duration.
    pub fn tail(mut self, tail: Option<SharedString>) -> Self {
        self.tail = tail;
        self
    }

    /// Makes a click on the line open what is under it, or close it.
    pub fn toggle(
        mut self,
        is_open: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.toggle = Some((is_open, Rc::new(on_click)));
        self
    }

    /// What it is to a screen reader, when it isn't a button.
    pub fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    /// Inside a card: lower, and without the inset.
    pub fn nested(mut self) -> Self {
        self.nested = true;
        self
    }
}

impl ParentElement for StepLine {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.label.extend(elements);
    }
}

impl RenderOnce for StepLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = Look::of(cx);
        let lead = match self.lead {
            Lead::None => None,
            Lead::Icon(icon, color) => {
                Some(Icon::new(icon).size(ICON).text_color(color.unwrap_or(look.faint)).into_any_element())
            }
            Lead::Dots(since) => Some(working_dots(since, cx).w(ICON).justify_center().into_any_element()),
        };
        let is_open = self.toggle.as_ref().map(|(is_open, _)| *is_open);
        let tail = self.tail.map(|tail| div().flex_none().text_size(META).text_color(look.faint).child(tail));
        let chevron = is_open.map(|is_open| {
            let icon = if is_open { IconName::ChevronDown } else { IconName::ChevronRight };
            Icon::new(icon).size(ICON).text_color(look.faint)
        });
        let label = div().flex().flex_1().min_w_0().items_baseline().gap_1p5().overflow_hidden();
        h_flex()
            .id(self.id)
            .aria_label(self.name)
            .test_support()
            .w_full()
            .gap(LEAD_GAP)
            .text_size(STEP)
            .line_height(STEP_LINE)
            .text_color(look.muted)
            .whitespace_nowrap()
            .map(|line| if self.nested { line.h(px(28.)) } else { line.h(ROW).px(INSET) })
            .map(|line| match self.toggle {
                Some((is_open, on_click)) => hoverable(line, cx)
                    .role(Role::Button)
                    .aria_expanded(is_open)
                    .on_click(move |event, window, cx| on_click(event, window, cx)),
                None => line.role(self.role),
            })
            .children(lead)
            .child(label.children(self.label))
            .children(tail)
            .children(chevron)
    }
}

/// The look of what can be clicked in the transcript.
pub fn hoverable<E: InteractiveElement + Styled>(line: E, cx: &App) -> E {
    let hover = Look::of(cx).hover;
    line.rounded(px(12.)).cursor_pointer().hover(move |line| line.bg(hover))
}

/// Three dots lit in turn, one a second since `at`: a continuous animation would redraw the window
/// at the display's rate for as long as the agent works. The view showing them ticks (`next_second`).
pub fn working_dots(at: f64, cx: &App) -> Div {
    let second = ((now_ms() - at) / 1000.).max(0.) as u64;
    let color = Look::of(cx).accent;
    h_flex().flex_none().gap_0p5().children((0..3).map(|dot| {
        let opacity = if second % 3 == dot { 1. } else { 0.4 };
        div().size_1().rounded_full().bg(color.opacity(opacity))
    }))
}
