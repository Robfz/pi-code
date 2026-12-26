//! The Changes tab: what isn't committed in the conversation's folder, or what its branch changed since it
//! left another. What it compares is in the conversation's review (`DiffMode`).

mod branch_picker;
mod toolbar;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::command::CommandState;
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::*;
use pi_code_client::api::{ApiError, DiffOf, Etag, Revalidated};
use pi_code_client::protocol::{GitBranches, GitDiff};

use super::TabView;
use super::stack::{FileStack, Outdated};
use super::states::{EmptyState, load_error, loading, not_a_repository, reload_error};
use crate::review::{DiffMode, Part, Review, ReviewChanged};
use crate::store::Store;
use crate::visible::{visible, visible_lines};

/// What can fail to be read.
const DIFF: &str = "the diff";
const BRANCHES: &str = "the branches";

enum State {
    Loading,
    /// `what` couldn't be loaded.
    Failed {
        what: &'static str,
        error: ApiError,
    },
    /// No base was picked, and the repository has no default.
    NoBase,
    /// So many files changed.
    Loaded(usize),
}

pub struct Changes {
    store: Entity<Store>,
    review: Entity<Review>,
    agent: String,
    stack: Entity<FileStack>,
    /// What the diff shown, or on its way, is of. None while there is no base.
    of: Option<DiffOf>,
    state: State,
    /// What couldn't be read again of what is shown, and why.
    failure: Option<(&'static str, ApiError)>,
    /// Stands for the diff shown.
    etag: Option<Etag>,
    request: Option<Task<()>>,
    /// Whether a branch was to be compared when the diff was last asked for.
    is_branch: bool,
    /// As last read. None before a branch is compared or could be.
    branches: Option<GitBranches>,
    branches_request: Option<Task<()>>,
    fetch: Option<Task<()>>,
    fetch_error: Option<SharedString>,
    /// The list of branches, while it is open.
    picker: Option<Entity<CommandState>>,
}

impl Changes {
    pub fn new(store: Entity<Store>, agent: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let stack = cx.new(|_| {
            let mut stack = FileStack::new(store.clone());
            stack.set_lead(move |_, cx| {
                let lead = this.update(cx, |this, cx| this.render_lead(cx));
                lead.unwrap_or_else(|_| div().into_any_element())
            });
            stack
        });
        cx.subscribe_in(&stack, window, |this, _, _: &Outdated, window, cx| this.load(window, cx)).detach();
        let review = store.read(cx).review.clone();
        cx.subscribe_in(&review, window, |this, _, ReviewChanged { agent, part }, window, cx| {
            if *agent == this.agent && *part == Part::Diff {
                this.load(window, cx);
            }
        })
        .detach();
        Self {
            store,
            review,
            agent,
            stack,
            of: None,
            state: State::Loading,
            failure: None,
            etag: None,
            request: None,
            is_branch: false,
            branches: None,
            branches_request: None,
            fetch: None,
            fetch_error: None,
            picker: None,
        }
    }

    fn mode<'a>(&self, cx: &'a App) -> &'a DiffMode {
        &self.review.read(cx).of(&self.agent).diff
    }

    fn set_mode(&self, change: impl FnOnce(&mut DiffMode), cx: &mut Context<Self>) {
        self.review.update(cx, |review, cx| review.set_diff_mode(&self.agent, change, cx));
    }

    /// The branch compared with, or that would be: the one picked, else the repository's default.
    fn base(&self, cx: &App) -> Option<String> {
        let default = || self.branches.as_ref().and_then(|branches| branches.default_branch.clone());
        self.mode(cx).base.clone().or_else(default)
    }

    /// What the mode says to compare. None without a base.
    fn wanted(&self, cx: &App) -> Option<DiffOf> {
        let mode = self.mode(cx);
        if !mode.branch {
            return Some(DiffOf::Uncommitted);
        }
        Some(DiffOf::Branch { base: self.base(cx)?, uncommitted: mode.uncommitted })
    }

    /// Asks for the diff. Of something else than the one shown, that and the reader's place in it go. One
    /// that is on its way is dropped with its task: it may have been answered before the change.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let is_branch = self.mode(cx).branch;
        let was_branch = std::mem::replace(&mut self.is_branch, is_branch);
        // When a branch comes to be compared there can be others than when they were last read.
        let needs_branches = is_branch && (!was_branch || self.branches.is_none());
        if needs_branches && self.branches_request.is_none() {
            self.load_branches(window, cx);
        }
        let wanted = self.wanted(cx);
        if wanted != self.of {
            self.of = wanted;
            self.show_state(State::Loading, cx);
        }
        self.request = None;
        let Some(of) = &self.of else {
            let state = if self.branches.is_some() { State::NoBase } else { State::Loading };
            return self.show_state(state, cx);
        };
        let request = self.store.read(cx).api.git_diff(&self.agent, of, self.etag.as_ref());
        self.request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| this.take_in(result, window, cx));
        }));
    }

    fn take_in(
        &mut self,
        result: Result<Revalidated<GitDiff>, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request = None;
        cx.notify();
        if result.is_ok() {
            self.forget_failure(DIFF, window, cx);
        }
        match result {
            Ok(Revalidated::Unchanged) => {}
            Ok(Revalidated::Changed { value, etag }) if value.files.is_empty() => {
                self.show_state(State::Loaded(0), cx);
                self.etag = etag;
                // For the name of the base that a clean tree offers.
                if self.branches.is_none() && self.branches_request.is_none() {
                    self.load_branches(window, cx);
                }
            }
            Ok(Revalidated::Changed { value, etag }) => {
                self.state = State::Loaded(value.files.len());
                self.etag = etag;
                self.stack.update(cx, |stack, cx| stack.show(value, false, window, cx));
                self.tell_count(cx);
            }
            Err(error) => self.fail(DIFF, error, window, cx),
        }
    }

    /// Says that `what` couldn't be read. A diff that is shown stays, unless the server says something of it.
    fn fail(&mut self, what: &'static str, error: ApiError, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Loaded(_)) || error.is_answer() {
            self.request = None;
            return self.show_state(State::Failed { what, error }, cx);
        }
        self.failure = Some((what, error));
        self.stack.update(cx, |stack, cx| stack.remeasure_lead(window, cx));
    }

    fn forget_failure(&mut self, what: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.failure.take_if(|(failed, _)| *failed == what).is_some() {
            self.stack.update(cx, |stack, cx| stack.remeasure_lead(window, cx));
        }
    }

    /// Shows a state without files.
    fn show_state(&mut self, state: State, cx: &mut Context<Self>) {
        self.state = state;
        self.failure = None;
        self.etag = None;
        self.stack.update(cx, |stack, cx| stack.clear(cx));
        self.tell_count(cx);
    }

    /// Tells the header of the conversation how many files changed.
    fn tell_count(&self, cx: &mut Context<Self>) {
        let count = match self.state {
            State::Loaded(count) => Some(count),
            State::Loading | State::Failed { .. } | State::NoBase => None,
        };
        self.review.update(cx, |review, cx| review.set_changed_files(&self.agent, count, cx));
    }

    fn load_branches(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let request = self.store.read(cx).api.git_branches(&self.agent);
        self.branches_request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| this.take_in_branches(result, window, cx));
        }));
    }

    fn take_in_branches(
        &mut self,
        result: Result<GitBranches, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.branches_request = None;
        cx.notify();
        match result {
            Ok(branches) => {
                self.branches = Some(branches);
                self.forget_failure(BRANCHES, window, cx);
                // The default can be another one, or the first that is known.
                if self.of.is_none() || self.wanted(cx) != self.of {
                    self.load(window, cx);
                }
            }
            Err(error) if self.mode(cx).branch => self.fail(BRANCHES, error, window, cx),
            // A clean tree then offers to compare with a branch, without its name.
            Err(_) => {}
        }
    }

    /// Brings the branches of `origin` up to date, then what is shown.
    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        self.fetch_error = None;
        let request = self.store.read(cx).api.git_fetch(&self.agent);
        self.fetch = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.fetch = None;
                match result {
                    Ok(()) => this.refresh(window, cx),
                    // It can quote git and the URL of the origin.
                    Err(error) => {
                        this.fetch_error = Some(visible_lines(&format!("Couldn't fetch: {error}")));
                        this.stack.update(cx, |stack, cx| stack.remeasure_lead(window, cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The toolbar, and what there is to say when there are no files.
    fn render_lead(&self, cx: &mut Context<Self>) -> AnyElement {
        if let State::Failed { error, .. } = &self.state
            && error.code() == Some("not_a_git_repo")
        {
            return not_a_repository().into_any_element();
        }
        let is_branch = self.mode(cx).branch;
        let fetch_error = self.fetch_error.clone().filter(|_| is_branch);
        let failure = self.failure.as_ref().map(|(what, error)| {
            reload_error(what, error, cx.listener(|this, _, window, cx| this.refresh(window, cx)), cx)
        });
        v_flex()
            .w_full()
            .child(self.render_toolbar(cx))
            .children(fetch_error.map(|error| toolbar::fetch_error(error, cx)))
            .children(failure)
            .children(self.render_state(is_branch, cx))
            .into_any_element()
    }

    /// None while there are files.
    fn render_state(&self, is_branch: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match &self.state {
            State::Loading => loading(cx),
            State::Failed { what, error } => {
                load_error(what, error, cx.listener(|this, _, window, cx| this.refresh(window, cx)), cx)
            }
            State::NoBase => {
                EmptyState::new(IconName::GitBranch, "Pick a base branch to compare with.").into_any_element()
            }
            State::Loaded(0) if is_branch => {
                let base = self.base(cx).unwrap_or_default();
                let title = visible(format!("No changes against {base}"));
                EmptyState::new(IconName::GitCompare, title).into_any_element()
            }
            State::Loaded(0) => EmptyState::new(IconName::CircleCheck, "No changes")
                .description("The working tree is clean.")
                .action(self.render_compare(cx))
                .into_any_element(),
            // Its patches are being read.
            State::Loaded(_) if self.stack.read(cx).len() == 0 => loading(cx),
            State::Loaded(_) => return None,
        })
    }

    /// The way from a clean tree to what the branch changed.
    fn render_compare(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let base = self.base(cx).unwrap_or_else(|| "branch".into());
        Button::new("compare-with-base")
            .outline()
            .small()
            .icon(IconName::GitCompare)
            .label(visible(format!("Compare with {base}")))
            .on_click(cx.listener(|this, _, _, cx| this.set_mode(|mode| mode.branch = true, cx)))
    }
}

impl TabView for Changes {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load(window, cx);
    }

    /// Reads the branches again too, where they are shown.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode(cx).branch {
            self.load_branches(window, cx);
        }
        self.load(window, cx);
    }

    fn is_busy(&self) -> bool {
        self.request.is_some() || self.branches_request.is_some()
    }
}

impl Render for Changes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.stack.clone())
    }
}
