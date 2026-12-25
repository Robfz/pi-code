//! The way back to the end of the transcript, over its bottom edge while the reader is away from it.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::store::Store;

const BUTTON: Pixels = px(36.);
/// The scrollbar, which the fade leaves clear.
const SCROLLBAR: Pixels = px(16.);

pub struct JumpToEnd {
    store: Entity<Store>,
}

impl JumpToEnd {
    pub fn new(store: Entity<Store>) -> Self {
        Self { store }
    }

    /// Whether the reader is away from the end.
    fn is_shown(&self, cx: &App) -> bool {
        self.store.read(cx).conversation.as_ref().is_some_and(|conversation| !conversation.is_at_end())
    }

    fn jump(&self, cx: &mut App) {
        self.store.update(cx, |store, cx| {
            if let Some(conversation) = &store.conversation {
                conversation.list.set_follow_mode(FollowMode::Tail);
                cx.notify();
            }
        });
    }
}

impl Render for JumpToEnd {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.is_shown(cx);
        // The list, laid out after this, can reach its end by that: in a window that grew, say.
        cx.defer_in(window, move |this, _, cx| {
            if this.is_shown(cx) != shown {
                cx.notify();
            }
        });
        let has_news = self.store.update(cx, |store, _| {
            store.conversation.as_mut().is_some_and(|conversation| {
                conversation.has_news &= shown;
                conversation.has_news
            })
        });
        let area = div().absolute().bottom_0().left_0().w_full();
        if !shown {
            return area;
        }
        let theme = cx.theme();
        let fade = linear_gradient(
            180.,
            linear_color_stop(theme.background.opacity(0.), 0.),
            linear_color_stop(theme.background, 1.),
        );
        let label = if has_news { "Jump to latest: new below" } else { "Jump to latest" };
        let button = Button::new("jump-to-end")
            .secondary()
            .icon(IconName::ArrowDown)
            .h(BUTTON)
            .rounded(BUTTON / 2.)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_md()
            .accessibility_label(label)
            .map(|button| match has_news {
                true => button.px_4().label("New below"),
                false => button.w(BUTTON).p_0().tooltip(label),
            })
            .on_click(cx.listener(|this, _, _, cx| this.jump(cx)));
        area.child(div().absolute().bottom_0().left_0().right(SCROLLBAR).h_6().bg(fade))
            .child(h_flex().pb_3().justify_center().child(button))
    }
}
