//! The tab of a pull request: its header, its description, and its diff between the commits it is pinned
//! to. New commits show once it is refreshed, which pins it to them.

mod description;
mod header;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use pi_code_client::api::{ApiError, DiffOf, Revalidated};
use pi_code_client::protocol::{GitDiff, PrAttachment};

use self::description::Description;
use self::header::header;
pub use self::header::opening;
use super::TabView;
use super::file_row::totals;
use super::stack::FileStack;
use super::states::{EmptyState, load_error, loading, not_a_repository};
use crate::store::Store;
use crate::views::look::Look;
use crate::views::show_error;
use crate::visible::visible_lines;

enum Diff {
    Loading,
    Failed(ApiError),
    Loaded(GitDiff),
}

pub struct PrTab {
    store: Entity<Store>,
    agent: String,
    number: u32,
    stack: Entity<FileStack>,
    /// None until the first one is parsed.
    description: Option<Description>,
    /// The one to show next, and what tells that it is parsed: shown before, it would move the files when it
    /// gets its height.
    next: Option<(Description, Option<Subscription>)>,
    diff: Diff,
    /// The commits whose diff was asked for last. None when that failed, so that it is asked for again.
    pins: Option<(String, String)>,
    /// Reads the diff.
    reading: Option<Task<()>>,
    /// Pins the pull request to its latest commits.
    refreshing: Option<Task<()>>,
}

impl PrTab {
    pub fn new(store: Entity<Store>, agent: String, number: u32, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let stack = cx.new(|_| {
            let mut stack = FileStack::new(store.clone());
            stack.set_lead(move |_, cx| {
                let lead = this.update(cx, |this, cx| this.render_lead(cx));
                lead.unwrap_or_else(|_| div().into_any_element())
            });
            stack
        });
        cx.observe(&stack, |this, _, cx| this.take_next_description(cx)).detach();
        Self {
            store,
            agent,
            number,
            stack,
            description: None,
            next: None,
            diff: Diff::Loading,
            pins: None,
            reading: None,
            refreshing: None,
        }
    }

    /// As it is pinned. None once it is closed, when its tab goes too.
    fn pr<'a>(&self, cx: &'a App) -> Option<&'a PrAttachment> {
        self.store.read(cx).open_prs().iter().find(|pr| pr.number == self.number)
    }

    /// Brings the title and the description up to the pull request.
    fn read_description(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pr) = self.pr(cx) else { return };
        let latest = self.next.as_ref().map(|(next, _)| next).or(self.description.as_ref());
        if latest.is_some_and(|description| description.is_of(pr)) {
            return;
        }
        let next = Description::new(&pr.clone(), window, cx);
        let parsed = next.state().cloned().map(|state| {
            cx.observe_in(&state, window, |this, _, window, cx| this.show_next_description(window, cx))
        });
        self.next = Some((next, parsed));
        self.show_next_description(window, cx);
    }

    /// Shows the next description once it is parsed. Over files it waits for these to be shown again: the
    /// stack notes what is in sight as it takes them in, and then tells, so that stays in place though what
    /// is above has another height.
    fn show_next_description(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.next.as_ref().is_some_and(|(next, _)| next.is_parsed(cx)) {
            if self.stack.read(cx).len() == 0 {
                self.take_next_description(cx);
            }
            self.show_files(window, cx);
        }
    }

    fn take_next_description(&mut self, cx: &mut Context<Self>) {
        if let Some((next, _)) = self.next.take_if(|(next, _)| next.is_parsed(cx)) {
            self.description = Some(next);
            cx.notify();
        }
    }

    /// Reads the diff between the pinned commits, which is always the same, unless it was.
    fn read_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pins = self.pr(cx).map(|pr| (pr.base_sha.clone(), pr.head_sha.clone()));
        if pins.is_none() || self.pins == pins {
            return;
        }
        self.pins = pins;
        let request = self.store.read(cx).api.git_diff(&self.agent, &DiffOf::Pr(self.number), None);
        // An answer still on its way, which is of other commits, is dropped with its task.
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| this.take_in(result, window, cx));
        }));
        cx.notify();
    }

    fn take_in(
        &mut self,
        result: Result<Revalidated<GitDiff>, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reading = None;
        cx.notify();
        match result {
            Ok(Revalidated::Changed { value, .. }) => {
                self.diff = Diff::Loaded(value);
                self.show_files(window, cx);
            }
            Ok(Revalidated::Unchanged) => {}
            Err(error) => {
                self.pins = None;
                self.diff = Diff::Failed(error);
                self.stack.update(cx, |stack, cx| stack.clear(cx));
            }
        }
    }

    /// Shows the files under the description. Also when only that is another one: out of sight, its height
    /// isn't found anew otherwise.
    fn show_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(_), Diff::Loaded(diff)) = (&self.description, &self.diff) {
            let diff = diff.clone();
            self.stack.update(cx, |stack, cx| stack.show(diff, true, window, cx));
        }
    }

    /// What comes before the files.
    fn render_lead(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(description) = &mut self.description else { return loading(cx) };
        let description = description.render(cx);
        let stack = self.stack.read(cx);
        let files = match &self.diff {
            Diff::Failed(error) if error.code() == Some("not_a_git_repo") => {
                not_a_repository().into_any_element()
            }
            Diff::Failed(error) => {
                let retry = cx.listener(|this, _, window, cx| {
                    this.diff = Diff::Loading;
                    this.read_diff(window, cx);
                });
                load_error("the diff", error, retry, cx)
            }
            Diff::Loaded(diff) if stack.len() == 0 && diff.files.is_empty() => {
                EmptyState::new(IconName::GitPullRequest, "No changes in this PR").into_any_element()
            }
            _ if stack.len() == 0 => loading(cx),
            _ => {
                let totals = totals(stack.len(), stack.counts(), &Look::of(cx));
                h_flex().px_3().py_2().child(totals).into_any_element()
            }
        };
        v_flex().w_full().child(description).child(files).into_any_element()
    }
}

impl TabView for PrTab {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_description(window, cx);
        self.read_diff(window, cx);
    }

    /// Reads the pull request again and pins it to its latest commits, of which the store tells.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let request = self.store.read(cx).api.refresh_pr(&self.agent, self.number);
        self.refreshing = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.refreshing = None;
                cx.notify();
                match result {
                    // The commits may be the same, and their diff have failed.
                    Ok(_) => this.reload(window, cx),
                    Err(error) => {
                        let failure = visible_lines(&format!("Couldn't refresh the PR: {error}"));
                        show_error(failure, window, cx);
                    }
                }
            });
        }));
        cx.notify();
    }

    fn is_busy(&self) -> bool {
        self.reading.is_some() || self.refreshing.is_some()
    }
}

impl Render for PrTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let refresh = cx.listener(|this, _, window, cx| this.refresh(window, cx));
        let header = self.pr(cx).map(|pr| header(pr, self.refreshing.is_some(), self.is_busy(), refresh, cx));
        v_flex()
            .size_full()
            .children(header)
            .child(div().flex_1().min_h_0().w_full().child(self.stack.clone()))
    }
}
