//! The open conversation's title, run status and place, with its menu at the end of the row.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::AgentInfo;
use pi_code_client::session::Session;

use super::clock::next_second;
use super::live_status::working_dots;
use super::session_menu::SessionMenu;
use super::{column, text_tone};
use crate::overview::{Status, base_name, project_path};
use crate::store::Store;

pub struct Header {
    store: Entity<Store>,
    menu: Entity<SessionMenu>,
    tick: Option<Task<()>>,
}

impl Header {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        Self { menu: cx.new(|cx| SessionMenu::new(store.clone(), cx)), store, tick: None }
    }

    /// The status that the user should know of here: the sidebar has the others.
    fn render_status(&self, status: Status, since: f64, cx: &App) -> Option<Div> {
        let theme = cx.theme();
        let line = h_flex().flex_none().gap_2().text_sm();
        Some(match status {
            Status::Working => {
                line.text_color(theme.muted_foreground).child(working_dots(since, cx)).child("Working")
            }
            Status::Input => line.text_color(text_tone(theme.warning, cx)).child("Waiting for you"),
            Status::Failed => line.text_color(text_tone(theme.danger, cx)).child("Failed"),
            Status::Finished | Status::Closed | Status::Idle => return None,
        })
    }

    /// Folder · branch, with a dot while the working tree has uncommitted changes.
    fn render_place(&self, agent: &AgentInfo, session: &Session, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let project = base_name(project_path(&agent.cwd, agent.layout.as_ref()));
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
            .child(part(IconName::Folder, project.to_owned()))
            .when_some(branch, |el, branch| el.child("·").child(part(IconName::GitBranch, branch)))
            .when(git.is_some_and(|git| git.dirty), |el| {
                el.child(div().size_1p5().flex_none().rounded_full().bg(muted))
            })
    }
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.clone();
        let store = store.read(cx);
        let bar = h_flex().relative().flex_none().h(px(60.)).border_b_1().border_color(cx.theme().border);
        let Some(session) = store.session() else { return bar };
        let agent = store.agents.get(&session.agent.id).unwrap_or(&session.agent);
        let run = &session.live.run;
        let working = run.active || run.retry.is_some() || run.compaction.is_some();
        let status = Status::of(Some(agent), working);
        let since = run.started_at.unwrap_or(0.);
        let title = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(store.title(agent));
        // Clear of the menu where the column reaches it.
        let details = h_flex()
            .min_w_0()
            .gap_4()
            .pr_6()
            .child(title)
            .children(self.render_status(status, since, cx))
            .child(self.render_place(agent, session, cx));
        let bar = bar.child(column(details)).child(div().absolute().right_4().child(self.menu.clone()));
        self.tick = (status == Status::Working).then(|| next_second(since, cx));
        bar
    }
}
