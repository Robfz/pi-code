//! The open conversation's title over its details, with room for controls at the end of the row.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::session::Session;

use super::folder;
use crate::store::Store;

pub struct Header {
    store: Entity<Store>,
}

impl Header {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store }
    }

    /// Folder, model and thinking level.
    fn render_details(&self, session: &Session, cx: &App) -> impl IntoElement {
        let model = session.state.as_ref().and_then(|s| s.model.as_ref());
        let thinking = session.state.as_ref().and_then(|s| s.thinking_level.clone());
        let details = [
            Some(folder(&session.agent.cwd)),
            model.map(|m| m.name.clone().unwrap_or_else(|| m.id.clone())),
            thinking.map(|level| format!("thinking {level}")),
        ];
        div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(details.into_iter().flatten().collect::<Vec<_>>().join(" · "))
    }
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let bar = h_flex().flex_none().px_6().py_3().border_b_1().border_color(cx.theme().border);
        let Some(session) = store.session() else { return bar };
        let title = div().truncate().font_weight(FontWeight::SEMIBOLD).child(store.title(&session.agent));
        bar.child(v_flex().flex_1().min_w_0().child(title).child(self.render_details(session, cx)))
    }
}
