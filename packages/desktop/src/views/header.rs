//! The open conversation's title, run status and place, with the review's button and the menu at the end of
//! the row.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{Status, base_name, project_path};

use super::clock::next_second;
use super::look::Look;
use super::panels::main_width;
use super::session_menu::session_menu;
use super::step_line::working_dots;
use super::{COLUMN, text_tone};
use crate::store::{OverviewChanged, Store};
use crate::tools::plural;
use crate::visible::visible;

pub const HEADER_HEIGHT: Pixels = px(60.);
/// The Review button.
const CHIP: Pixels = px(32.);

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
    /// Whether the review pane is open.
    reviewing: bool,
    /// How many files the pane lists as changed. What it knows while it is closed may be old.
    changed_files: Option<usize>,
}

pub struct Header {
    store: Entity<Store>,
    shown: Option<Shown>,
    tick: Option<Task<()>>,
}

impl Shown {
    fn new(store: &Store, cx: &App) -> Option<Self> {
        let session = store.session()?;
        let agent = store.agents.get(&session.agent.id).unwrap_or(&session.agent);
        let run = &session.live.run;
        let working = run.active || run.retry.is_some() || run.compaction.is_some();
        let git = session.git_status.status();
        let review = store.review.read(cx).of(&session.agent.id);
        Some(Self {
            title: visible(store.title(agent)),
            status: Status::of(Some(agent), working),
            since: run.started_at.unwrap_or(0.),
            project: visible(base_name(project_path(&agent.cwd, agent.layout.as_ref())).to_owned()),
            branch: git.and_then(|git| git.branch.clone()).map(visible),
            dirty: git.is_some_and(|git| git.dirty),
            asking: store.is_asking(),
            reviewing: review.pane_open,
            changed_files: review.changed_files.filter(|_| review.pane_open),
        })
    }
}

impl Header {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |this, _, cx| this.sync(cx)).detach();
        // The title can come from the list of sessions.
        cx.subscribe(&store, |this, _, _: &OverviewChanged, cx| this.sync(cx)).detach();
        let review = store.read(cx).review.clone();
        cx.observe(&review, |this, _, cx| this.sync(cx)).detach();
        let shown = Shown::new(store.read(cx), cx);
        Self { store, shown, tick: None }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let shown = Shown::new(self.store.read(cx), cx);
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

    /// Folder · branch, with a dot while the working tree has uncommitted changes. Beside the review pane
    /// there is no room for the folder.
    fn render_place(shown: &Shown, cx: &App) -> Div {
        let muted = cx.theme().muted_foreground;
        let part = |icon: IconName, name: &'static str, text: SharedString| {
            h_flex()
                .id(name)
                .test_support()
                .role(Role::Label)
                .aria_label(format!("{name} {text}"))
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
            .when(!shown.reviewing, |el| el.child(part(IconName::Folder, "Folder", shown.project.clone())))
            .when(!shown.reviewing && shown.branch.is_some(), |el| el.child("·"))
            .children(shown.branch.clone().map(|branch| part(IconName::GitBranch, "Branch", branch)))
            .when(shown.dirty, |el| el.child(div().size_1p5().flex_none().rounded_full().bg(muted)))
    }

    /// Opens the review pane, or closes it. It says how many files changed, or that some did while the pane
    /// is closed.
    fn render_review(&self, shown: &Shown, cx: &mut Context<Self>) -> Button {
        let look = Look::of(cx);
        let count = shown.changed_files.filter(|count| *count > 0);
        let label = match count {
            Some(count) => format!("Review, {}", plural(count, "changed file", "changed files")),
            None if shown.dirty => "Review, uncommitted changes".to_owned(),
            None => "Review".to_owned(),
        };
        let (ground, color) = match shown.reviewing {
            true => (look.accent_soft, look.accent),
            false => (look.chip, look.subtle),
        };
        let dot = || div().size_1p5().flex_none().rounded_full().bg(look.muted);
        Button::new("review-toggle")
            .ghost()
            .toggled(shown.reviewing)
            .h(CHIP)
            .px_3()
            .rounded(CHIP / 2.)
            .bg(ground)
            .accessibility_label(label)
            .tooltip("Review changes")
            .child(Icon::new(IconName::GitCompare).small().text_color(color))
            .child(div().text_color(color).child("Review"))
            .children(count.map(|count| {
                div().text_color(color).font_weight(FontWeight::SEMIBOLD).child(count.to_string())
            }))
            .when(count.is_none() && shown.dirty, |chip| chip.child(dot()))
            .on_click(cx.listener(|this, _, _, cx| {
                let store = this.store.read(cx);
                let Some(agent) = store.open_agent().map(|agent| agent.id.clone()) else { return };
                store.review.clone().update(cx, |review, cx| review.toggle_pane(&agent, cx));
            }))
    }
}

impl Render for Header {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        super::renders::count(&super::renders::HEADER);
        let bar = h_flex().size_full().border_b_1().border_color(cx.theme().border);
        let Some(shown) = &self.shown else { return bar };
        let title = div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(shown.title.clone());
        let details = h_flex()
            .flex_1()
            .min_w_0()
            .gap_4()
            .child(title)
            .children(Self::render_status(shown.status, shown.since, cx))
            .child(Self::render_place(shown, cx));
        let controls = h_flex()
            .flex_none()
            .gap_2()
            .child(self.render_review(shown, cx))
            .child(session_menu(&self.store, shown.asking));
        // The title is where the transcript's column starts, also where the controls reach into that.
        let margin = ((main_width(window, cx) - COLUMN) / 2.).max(px(0.));
        let bar = bar.pl(margin + px(24.)).pr_4().gap_3().child(details).child(controls);
        let since = (shown.status == Status::Working).then_some(shown.since);
        self.tick = since.map(|since| next_second(since, cx));
        bar
    }
}
