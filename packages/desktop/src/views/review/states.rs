//! What a tab shows while it has nothing else to: that it loads, failed or is empty.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, v_flex};
use gpui_kit::*;
use pi_code_client::api::ApiError;

use crate::views::error_text;
use crate::views::look::{Look, META, MICRO, STEP, STEP_LINE};
use crate::visible::visible_lines;

/// Three bars. They don't move, as that would draw the window for as long as it takes.
pub fn loading(cx: &App) -> AnyElement {
    let fill = Look::of(cx).fill;
    let bar = || div().h(px(28.)).rounded(cx.theme().radius).bg(fill);
    v_flex()
        .id("loading")
        .test_support()
        .role(Role::Status)
        .aria_label("Loading")
        .w_full()
        .gap_2()
        .p_3()
        .children([bar(), bar(), bar()])
        .into_any_element()
}

/// An icon over what there is to say, in the middle.
#[derive(IntoElement)]
pub struct EmptyState {
    icon: IconName,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
}

impl EmptyState {
    pub fn new(icon: IconName, title: impl Into<SharedString>) -> Self {
        Self { icon, title: title.into(), description: None, action: None }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    #[allow(dead_code, reason = "for the tabs of the review pane")]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = Look::of(cx);
        let icon = div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded_full()
            .bg(look.chip)
            .child(Icon::new(self.icon).size(px(20.)).text_color(look.muted));
        let title = div()
            .id("empty-state")
            .test_support()
            .role(Role::Label)
            .aria_label(self.title.clone())
            .font_weight(FontWeight::MEDIUM)
            .child(self.title);
        let description =
            self.description.map(|text| div().text_size(MICRO).text_color(look.muted).child(text));
        v_flex()
            .w_full()
            .items_center()
            .gap_3()
            .px_6()
            .py_16()
            .text_center()
            .text_size(STEP)
            .line_height(STEP_LINE)
            .child(icon)
            .child(v_flex().items_center().gap_1().child(title).children(description))
            .children(self.action)
    }
}

pub fn not_a_repository() -> EmptyState {
    EmptyState::new(IconName::File, "This project isn't a git repository.")
}

/// Why `what`, such as "the diff", isn't there, with a way to ask for it again.
pub fn load_error(
    what: &str,
    error: &ApiError,
    retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    // It can quote git, GitHub and names of files.
    let text = visible_lines(&format!("Couldn't load {what}: {error}"));
    v_flex()
        .w_full()
        .items_start()
        .gap_2()
        .p_3()
        .text_size(META)
        .child(div().w_full().min_w_0().child(error_text(text, cx)))
        .child(Button::new("retry-review").small().outline().label("Retry").on_click(retry))
        .into_any_element()
}
