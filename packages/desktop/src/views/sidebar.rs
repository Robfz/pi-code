//! New conversation, over the list of every conversation.

use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::*;

use super::project_picker::ProjectPicker;
use super::session_list::SessionList;
use crate::store::Store;

pub struct Sidebar {
    store: Entity<Store>,
    sessions: Entity<SessionList>,
}

impl Sidebar {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sessions = cx.new(|cx| SessionList::new(store.clone(), window, cx));
        Self { store, sessions }
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let new = Button::new("new-conversation")
            .outline()
            .small()
            .w_full()
            .icon(IconName::Plus)
            .label("New conversation")
            .on_click(cx.listener(|this, _, window, cx| ProjectPicker::open(this.store.clone(), window, cx)));
        v_flex()
            .w(px(280.))
            .h_full()
            .flex_none()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .child(h_flex().flex_none().px_2().pt_3().pb_2().child(new))
            .child(div().flex_1().min_h_0().child(self.sessions.clone()))
    }
}
