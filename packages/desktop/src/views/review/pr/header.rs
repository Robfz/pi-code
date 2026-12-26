//! The line over a pull request's files: its state, number and title, and what leads to GitHub.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::{PrAttachment, PrState};

use super::super::states::loading;
use crate::views::look::{Look, MICRO, MICRO_LINE, SMALL_ICON};
use crate::visible::visible;
use crate::web_url::WebUrl;

const HEIGHT: Pixels = px(36.);

fn line(cx: &App) -> Div {
    h_flex()
        .flex_none()
        .w_full()
        .h(HEIGHT)
        .px_3()
        .gap_2()
        .border_b_1()
        .border_color(cx.theme().border)
        .text_size(MICRO)
        .line_height(MICRO_LINE)
}

fn state(state: PrState) -> (&'static str, IconName) {
    match state {
        PrState::Open => ("Open", IconName::GitPullRequest),
        PrState::Merged => ("Merged", IconName::GitMerge),
        PrState::Closed => ("Closed", IconName::GitPullRequestClosed),
    }
}

/// The number, which leads to the pull request on GitHub if its URL can be opened.
fn number(number: u32, url: Option<SharedString>, look: &Look) -> AnyElement {
    let text = look.mono(div()).flex_none().text_size(MICRO).child(format!("#{number}"));
    let Some(url) = url else { return text.into_any_element() };
    text.id("pr-number")
        .role(Role::Link)
        .aria_label(format!("#{number} on GitHub"))
        .test_support()
        .text_color(look.link)
        .cursor_pointer()
        .hover(|link| link.underline())
        .on_click(move |_, _, cx| cx.open_url(&url))
        .into_any_element()
}

/// The pull request's line. Where there is little room its title gives way. `is_refreshing` says that it is
/// being read again, and `is_busy` that it can't be for now.
pub fn header(
    pr: &PrAttachment,
    is_refreshing: bool,
    is_busy: bool,
    refresh: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let look = Look::of(cx);
    let color = look.pr_state(pr.state);
    let (state, icon) = state(pr.state);
    let url = WebUrl::parse(&pr.url).map(|url| url.url);
    let title = visible(pr.title.clone());
    let shown_title = div()
        .id("pr-title")
        .flex_1()
        .min_w_0()
        .truncate()
        .child(title.clone())
        .when(!title.is_empty(), |line| {
            line.tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
        });
    let chip = div()
        .id("pr-state")
        .role(Role::Label)
        .aria_label(state)
        .test_support()
        .flex_none()
        .px_1p5()
        .py_0p5()
        .rounded(px(6.))
        .bg(color.opacity(0.12))
        .text_color(color)
        .child(state);
    let outdated = || {
        let refresh = Button::new("refresh-pr")
            .link()
            .xsmall()
            .px_0()
            .label("Refresh")
            .loading(is_refreshing)
            .disabled(is_busy)
            .on_click(refresh);
        h_flex()
            .id("pr-outdated")
            .role(Role::Group)
            .aria_label("Outdated")
            .test_support()
            .flex_none()
            .gap_1()
            .text_color(look.muted)
            .child("Outdated ·")
            .child(refresh)
    };
    line(cx)
        .child(Icon::new(icon).size(SMALL_ICON).flex_none().text_color(color))
        .child(number(pr.number, url.clone(), &look))
        .child(shown_title)
        .child(chip)
        .when(pr.is_outdated(), |line| line.child(outdated()))
        .when_some(url, |line, url| {
            let open = Button::new("open-on-github")
                .ghost()
                .xsmall()
                .icon(IconName::ExternalLink)
                .tooltip("Open on GitHub")
                .accessibility_label("Open on GitHub")
                .on_click(move |_, _, cx| cx.open_url(&url));
            line.child(open)
        })
}

/// What the tab of a pull request shows while it is being opened.
pub fn opening(cx: &App) -> AnyElement {
    let title = div().h(px(14.)).w(relative(0.66)).rounded(cx.theme().radius).bg(Look::of(cx).fill);
    v_flex().size_full().child(line(cx).child(title)).child(loading(cx)).into_any_element()
}
