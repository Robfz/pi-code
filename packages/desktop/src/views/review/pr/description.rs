//! What a pull request says of itself: its title, and its description as Markdown.

use gpui_kit::component::text::TextViewState;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use pi_code_client::protocol::PrAttachment;

use crate::views::look::{BODY, BODY_LINE, Look, STEP, STEP_LINE};
use crate::views::markdown::{MarkdownView, References};
use crate::views::selectable;
use crate::visible::visible;

pub struct Description {
    title: String,
    body: SharedString,
    /// The body parsed. None for a blank one.
    text: Option<MarkdownView>,
}

impl Description {
    pub fn new(pr: &PrAttachment, window: &mut Window, cx: &mut App) -> Self {
        let body = SharedString::from(pr.body.clone());
        let text =
            (!body.trim().is_empty()).then(|| MarkdownView::new(&body, false, References::Plain, window, cx));
        Self { title: pr.title.clone(), body, text }
    }

    /// Whether the pull request still says this.
    pub fn is_of(&self, pr: &PrAttachment) -> bool {
        self.title == pr.title && *self.body == *pr.body
    }

    /// What tells that the body is parsed.
    pub fn state(&self) -> Option<&Entity<TextViewState>> {
        self.text.as_ref().map(MarkdownView::state)
    }

    /// Whether it has its height: a long body is parsed in the background, and empty until then.
    pub fn is_parsed(&self, cx: &App) -> bool {
        self.state().is_none_or(|state| !state.read(cx).is_parsing())
    }

    pub fn render(&mut self, cx: &mut App) -> AnyElement {
        let look = Look::of(cx);
        let title = selectable(&"pr-description-title".into(), &visible(self.title.clone()))
            .text_size(BODY)
            .line_height(BODY_LINE)
            .font_weight(FontWeight::SEMIBOLD);
        let body = match &mut self.text {
            Some(text) => {
                // Another theme has other colours for its code.
                text.update(&self.body, false, cx);
                text.view().into_any_element()
            }
            None => div().text_color(look.muted).child("No description").into_any_element(),
        };
        v_flex()
            .id("pr-description")
            .test_support()
            .role(Role::Region)
            .aria_label("Description")
            .w_full()
            .gap_2()
            .p_3()
            .border_b_1()
            .border_color(look.hairline)
            .text_size(STEP)
            .line_height(STEP_LINE)
            .child(title)
            .child(div().w_full().min_w_0().child(body))
            .into_any_element()
    }
}
