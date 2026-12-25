//! The open conversation's title, run status and place, with its menu at the end of the row.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::AgentInfo;
use pi_code_client::session::Session;

use super::session_menu::SessionMenu;
use crate::store::Store;

pub struct Header {
    store: Entity<Store>,
    menu: Entity<SessionMenu>,
}

/// The last segment of the repository's path, or of the folder's outside one.
fn place(agent: &AgentInfo) -> String {
    let path = agent.layout.as_ref().map_or(&agent.cwd, |layout| &layout.repo);
    path.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_owned()
}

impl Header {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { menu: cx.new(|_| SessionMenu::new(store.clone())), store }
    }

    fn render_status(&self, agent: &AgentInfo, session: &Session, cx: &App) -> Option<Div> {
        let theme = cx.theme();
        let run = &session.live.run;
        let working = run.active || run.retry.is_some() || run.compaction.is_some();
        let (color, text) = if agent.attention == "input" || agent.status == "awaiting_trust" {
            (theme.warning, "Waiting for you")
        } else if working || agent.is_streaming || agent.status == "starting" {
            (theme.info, "Working")
        } else if agent.attention == "failed" {
            (theme.danger, "Failed")
        } else {
            return None;
        };
        let dot = div().size_1p5().rounded_full().bg(color);
        Some(h_flex().flex_none().gap_2().text_sm().text_color(color).child(dot).child(text))
    }

    /// Folder · branch, with a dot while the working tree has uncommitted changes.
    fn render_place(&self, agent: &AgentInfo, session: &Session, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let part = |icon: IconName, text: String| {
            h_flex()
                .min_w_0()
                .gap_1p5()
                .child(Icon::new(icon).xsmall())
                .child(div().min_w_0().truncate().child(text))
        };
        let git = session.git_status.as_ref();
        let branch = git.and_then(|git| git.branch.clone());
        h_flex()
            .min_w_0()
            .gap_2()
            .text_sm()
            .text_color(muted)
            .child(part(IconName::Folder, place(agent)))
            .when_some(branch, |el, branch| el.child("·").child(part(IconName::GitBranch, branch)))
            .when(git.is_some_and(|git| git.dirty), |el| {
                el.child(div().size_1p5().flex_none().rounded_full().bg(muted))
            })
    }
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let bar = h_flex()
            .relative()
            .flex_none()
            .h(px(60.))
            .px_6()
            .justify_center()
            .border_b_1()
            .border_color(cx.theme().border);
        let Some(session) = store.session() else { return bar };
        let agent = store.agents.get(&session.agent.id).unwrap_or(&session.agent);
        let title = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(store.title(agent));
        // On the transcript column's left edge, clear of the menu.
        let column = h_flex().w_full().max_w(px(820.)).min_w_0().gap_4().pr_8();
        bar.child(
            column
                .child(title)
                .children(self.render_status(agent, session, cx))
                .child(self.render_place(agent, session, cx)),
        )
        .child(div().absolute().right_4().child(self.menu.clone()))
    }
}
