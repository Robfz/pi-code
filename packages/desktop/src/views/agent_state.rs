//! What the agent's process needs or lacks: the project-trust prompt, starting and exited.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::*;
use pi_code_client::api::Pending;
use pi_code_client::protocol::AgentInfo;

use super::{card, show_error};
use crate::store::Store;

pub struct AgentState {
    store: Entity<Store>,
    /// The agent a request is on its way for.
    busy: Option<String>,
    /// The agent whose trust prompt took the focus.
    prompted: Option<String>,
    /// The prompt's own focus, not a button's: a key typed as it appears must not answer it, since pi
    /// remembers the answer.
    prompt: FocusHandle,
}

impl AgentState {
    pub fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&store, window, |this, store, window, cx| {
            let agent = store.read(cx).session().map(|session| &session.agent);
            let prompted = agent.filter(|a| a.status == "awaiting_trust").map(|a| a.id.clone());
            if prompted != this.prompted {
                this.prompted = prompted;
                this.focus(window, cx);
            }
            cx.notify();
        })
        .detach();
        Self { store, busy: None, prompted: None, prompt: cx.focus_handle() }
    }

    /// Focuses the trust prompt, if there is one. A modal dialog keeps the focus.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if self.prompted.is_some() && !window.has_active_dialog(cx) {
            self.prompt.focus(window, cx);
        }
    }

    /// The agent's new status comes back as an event.
    fn send(&mut self, agent: &str, sent: Pending<AgentInfo>, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = Some(agent.to_owned());
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = None;
                cx.notify();
                if let Err(error) = result {
                    show_error(error, window, cx);
                }
            });
        })
        .detach();
    }

    fn render_trust(&self, agent: &AgentInfo, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let cwd = agent.trust_prompt.as_ref().map_or(&agent.cwd, |prompt| &prompt.cwd);
        let busy = self.busy.as_ref() == Some(&agent.id) || self.store.read(cx).is_behind();
        let answer = |trusted: bool| {
            let id = agent.id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let sent = this.store.read(cx).api.trust_agent(&id, trusted);
                this.send(&id, sent, window, cx);
            })
        };
        card(cx)
            .id("trust-prompt")
            .track_focus(&self.prompt)
            .role(Role::Dialog)
            .aria_label("Trust this project?")
            .test_support()
            .p_4()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .font_weight(FontWeight::MEDIUM)
                    .child(Icon::new(gpui_kit::assets::IconName::ShieldQuestionMark).small())
                    .child("Trust this project?"),
            )
            .child(
                div()
                    .rounded(theme.radius)
                    .bg(theme.muted)
                    .px_2()
                    .py_1()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .child(cwd.clone()),
            )
            .child(div().text_sm().text_color(theme.muted_foreground).child(
                "Trusting loads the project's own pi resources — extensions, skills, prompt templates and \
                 settings from its .pi folder. Extensions run code on this machine. pi remembers the answer.",
            ))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("decline")
                            .outline()
                            .label("Don't trust")
                            .disabled(busy)
                            .on_click(answer(false)),
                    )
                    .child(
                        Button::new("trust").primary().label("Trust").disabled(busy).on_click(answer(true)),
                    ),
            )
    }

    fn render_exited(&self, agent: &AgentInfo, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let title = match agent.exit_code {
            Some(code) => format!("pi exited with code {code}"),
            None => "pi exited".into(),
        };
        let stderr = (!agent.stderr_tail.is_empty()).then(|| {
            div()
                .id("stderr")
                .max_h(px(240.))
                .overflow_y_scroll()
                .rounded(theme.radius)
                .bg(theme.muted)
                .p_2()
                .font_family(theme.mono_font_family.clone())
                .text_xs()
                .child(agent.stderr_tail.join("\n"))
        });
        let id = agent.id.clone();
        let store = self.store.read(cx);
        let is_leaving = store.overview().row(&id).is_some_and(|row| store.is_leaving(row));
        v_flex()
            .id("exited")
            .role(Role::Group)
            .aria_label(title.clone())
            .test_support()
            .gap_3()
            .p_3()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.danger.opacity(0.4))
            .bg(theme.danger.opacity(0.05))
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
            .children(stderr)
            .child(
                h_flex().justify_end().child(
                    Button::new("restart")
                        .primary()
                        .icon(Icon::new(gpui_kit::assets::IconName::RotateCcw))
                        .label("Restart")
                        .disabled(is_leaving || self.busy.as_ref() == Some(&agent.id))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let sent = this.store.read(cx).api.restart_agent(&id);
                            this.send(&id, sent, window, cx);
                        })),
                ),
            )
    }
}

impl Render for AgentState {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.clone();
        let Some(agent) = store.read(cx).session().map(|session| session.agent.clone()) else {
            return div();
        };
        match agent.status.as_str() {
            "awaiting_trust" => div().pb_2().child(self.render_trust(&agent, cx)),
            "starting" => div().child(
                h_flex()
                    .id("starting")
                    .role(Role::Status)
                    .aria_label("Starting pi…")
                    .test_support()
                    .justify_center()
                    .gap_2()
                    .py_12()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(Spinner::new().small())
                    .child("Starting pi…"),
            ),
            "exited" => div().pb_2().child(self.render_exited(&agent, cx)),
            _ => div(),
        }
    }
}
