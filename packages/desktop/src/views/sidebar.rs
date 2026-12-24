//! The live agents, most recently prompted first.

use std::cmp::Reverse;

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::AgentInfo;

use super::folder;
use crate::store::Store;

pub struct Sidebar {
    store: Entity<Store>,
    scroll: ScrollHandle,
}

impl Sidebar {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { store, scroll: ScrollHandle::new() }
    }

    fn render_agent(&self, agent: &AgentInfo, store: &Store, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (hover, active, muted) = (theme.sidebar_accent, theme.sidebar_accent, theme.muted_foreground);
        let dot = match (agent.is_streaming, agent.attention.as_str()) {
            (_, "input") => theme.warning,
            (_, "failed") => theme.danger,
            (true, _) => theme.info,
            (_, "finished") => theme.success,
            _ => theme.border,
        };
        let folder = folder(&agent.cwd);
        let place = match store.branches.get(&agent.cwd) {
            Some(branch) => format!("{folder} · {branch}"),
            None => folder,
        };
        let id = agent.id.clone();
        h_flex()
            .id(SharedString::from(agent.id.clone()))
            .gap_2()
            .px_3()
            .py_1p5()
            .rounded_md()
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .when(store.is_open(&agent.id), |el| el.bg(active))
            .child(div().size_2().flex_none().rounded_full().bg(dot))
            .child(
                v_flex()
                    .min_w_0()
                    .child(div().text_sm().truncate().child(store.title(agent)))
                    .child(div().text_xs().text_color(muted).truncate().child(place)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.store.update(cx, |store, cx| store.select(id.clone(), cx));
            }))
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let last_prompt = |agent: &AgentInfo| {
            let session = agent.session_file.as_ref().and_then(|file| store.sessions.get(file));
            session.and_then(|s| s.last_prompt_at.clone())
        };
        let mut agents: Vec<&AgentInfo> = store.agents.values().collect();
        agents.sort_by_cached_key(|agent| (Reverse(last_prompt(agent)), agent.id.clone()));
        let theme = cx.theme();
        v_flex()
            .w(px(280.))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .id("agents")
                    .size_full()
                    .p_2()
                    .pt_8()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(agents.into_iter().map(|agent| self.render_agent(agent, store, cx))),
            )
    }
}
