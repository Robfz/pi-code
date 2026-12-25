//! The open conversation's title, run status and place, with its menu at the end of the row.

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::clock::next_second;
use super::live_status::working_dots;
use super::session_menu::session_menu;
use super::{column, text_tone};
use crate::overview::{Status, base_name, project_path};
use crate::store::{OverviewChanged, Store};

pub const HEADER_HEIGHT: Pixels = px(60.);

/// What the header shows, to render it only when that changes.
#[derive(PartialEq)]
struct Shown {
    title: SharedString,
    status: Status,
    /// When the run started.
    since: f64,
    project: SharedString,
    branch: Option<SharedString>,
    /// The working tree has uncommitted changes.
    dirty: bool,
    asking: bool,
}

pub struct Header {
    store: Entity<Store>,
    shown: Option<Shown>,
    tick: Option<Task<()>>,
}

impl Shown {
    fn new(store: &Store) -> Option<Self> {
        let session = store.session()?;
        let agent = store.agents.get(&session.agent.id).unwrap_or(&session.agent);
        let run = &session.live.run;
        let working = run.active || run.retry.is_some() || run.compaction.is_some();
        let git = session.git_status.as_ref();
        Some(Self {
            title: store.title(agent),
            status: Status::of(Some(agent), working),
            since: run.started_at.unwrap_or(0.),
            project: base_name(project_path(&agent.cwd, agent.layout.as_ref())).to_owned().into(),
            branch: git.and_then(|git| git.branch.clone()).map(SharedString::from),
            dirty: git.is_some_and(|git| git.dirty),
            asking: store.is_asking(),
        })
    }
}

impl Header {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |this, _, cx| this.sync(cx)).detach();
        // The title can come from the list of sessions.
        cx.subscribe(&store, |this, _, _: &OverviewChanged, cx| this.sync(cx)).detach();
        let shown = Shown::new(store.read(cx));
        Self { store, shown, tick: None }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let shown = Shown::new(self.store.read(cx));
        if shown != self.shown {
            self.shown = shown;
            cx.notify();
        }
    }

    /// The status that the user should know of here: the sidebar has the others.
    fn render_status(status: Status, since: f64, cx: &App) -> Option<Div> {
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
    fn render_place(shown: &Shown, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let part = |icon: IconName, text: SharedString| {
            h_flex()
                .min_w_0()
                .gap_1p5()
                .child(Icon::new(icon).xsmall())
                .child(div().min_w_0().truncate().child(text))
        };
        h_flex()
            .min_w_0()
            .gap_2()
            .text_sm()
            .text_color(muted)
            .child(part(IconName::Folder, shown.project.clone()))
            .when_some(shown.branch.clone(), |el, branch| {
                el.child("·").child(part(IconName::GitBranch, branch))
            })
            .when(shown.dirty, |el| el.child(div().size_1p5().flex_none().rounded_full().bg(muted)))
    }
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::HEADER);
        let bar = h_flex().relative().size_full().border_b_1().border_color(cx.theme().border);
        let Some(shown) = &self.shown else { return bar };
        let title = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(shown.title.clone());
        // Clear of the menu where the column reaches it.
        let details = h_flex()
            .min_w_0()
            .gap_4()
            .pr_6()
            .child(title)
            .children(Self::render_status(shown.status, shown.since, cx))
            .child(Self::render_place(shown, cx));
        let menu = session_menu(&self.store, shown.asking);
        let bar = bar.child(column(details)).child(div().absolute().right_4().child(menu));
        let since = (shown.status == Status::Working).then_some(shown.since);
        self.tick = since.map(|since| next_second(since, cx));
        bar
    }
}
