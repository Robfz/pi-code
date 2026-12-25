//! The Changes tab: what isn't committed in the conversation's folder.

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use pi_code_client::api::{ApiError, DiffOf, Etag, Revalidated};
use pi_code_client::protocol::GitDiff;

use super::TabView;
use super::file_row::totals;
use super::stack::FileStack;
use super::states::{EmptyState, load_error, loading, not_a_repository};
use crate::store::Store;
use crate::views::look::Look;

enum State {
    Loading,
    Failed(ApiError),
    /// So many files changed.
    Loaded(usize),
}

pub struct Changes {
    store: Entity<Store>,
    agent: String,
    stack: Entity<FileStack>,
    state: State,
    /// Stands for the diff shown.
    etag: Option<Etag>,
    request: Option<Task<()>>,
}

impl Changes {
    pub fn new(store: Entity<Store>, agent: String, cx: &mut Context<Self>) -> Self {
        let this = cx.weak_entity();
        let stack = cx.new(|_| {
            let mut stack = FileStack::new(store.clone());
            stack.set_lead(move |window, cx| {
                let lead = this.update(cx, |this, cx| this.render_lead(window, cx));
                lead.unwrap_or_else(|_| div().into_any_element())
            });
            stack
        });
        Self { store, agent, stack, state: State::Loading, etag: None, request: None }
    }

    fn take_in(
        &mut self,
        result: Result<Revalidated<GitDiff>, ApiError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.request = None;
        cx.notify();
        match result {
            Ok(Revalidated::Unchanged) => {}
            Ok(Revalidated::Changed { value, etag }) => {
                self.state = State::Loaded(value.files.len());
                self.etag = etag;
                self.stack.update(cx, |stack, cx| stack.show(value, false, window, cx));
            }
            Err(error) => {
                self.state = State::Failed(error);
                self.etag = None;
                self.stack.update(cx, |stack, cx| stack.clear(cx));
            }
        }
        let count = match self.state {
            State::Loaded(count) => Some(count),
            State::Loading | State::Failed(_) => None,
        };
        let review = self.store.read(cx).review.clone();
        review.update(cx, |review, cx| review.set_changed_files(&self.agent, count, cx));
    }

    fn render_lead(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.state {
            State::Loading => loading(cx),
            State::Failed(error) if error.code() == Some("not_a_git_repo") => {
                not_a_repository().into_any_element()
            }
            State::Failed(error) => {
                load_error("the diff", error, cx.listener(|this, _, window, cx| this.reload(window, cx)), cx)
            }
            State::Loaded(0) => EmptyState::new(IconName::CircleCheck, "No changes")
                .description("The working tree is clean.")
                .into_any_element(),
            State::Loaded(_) => {
                let stack = self.stack.read(cx);
                let totals = totals(stack.len(), stack.counts(), &Look::of(cx));
                h_flex().px_3().py_2().justify_end().child(totals).into_any_element()
            }
        }
    }
}

impl TabView for Changes {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = self.store.read(cx).api.git_diff(&self.agent, &DiffOf::Uncommitted, self.etag.as_ref());
        // One that is on its way is dropped with its task: it may have been answered before the change.
        self.request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| this.take_in(result, window, cx));
        }));
        cx.notify();
    }

    fn is_busy(&self) -> bool {
        self.request.is_some()
    }
}

impl Render for Changes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.stack.clone())
    }
}
