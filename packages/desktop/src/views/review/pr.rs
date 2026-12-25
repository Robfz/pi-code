//! The tab of a pull request: its diff between the commits it is pinned to.

use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::api::{ApiError, DiffOf, Revalidated};
use pi_code_client::protocol::PrAttachment;

use super::TabView;
use super::stack::FileStack;
use super::states::{load_error, loading};
use crate::store::Store;
use crate::views::look::{Look, MICRO};
use crate::views::show_error;
use crate::visible::visible;

/// The header, which the files scroll under.
const HEADER: Pixels = px(36.);

pub struct PrTab {
    store: Entity<Store>,
    agent: String,
    number: u32,
    stack: Entity<FileStack>,
    /// The commits whose diff is shown or on its way.
    shown: Option<(String, String)>,
    error: Option<ApiError>,
    /// Reads the diff, or reads the pull request again.
    request: Option<Task<()>>,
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
        Self { store, agent, number, stack, shown: None, error: None, request: None }
    }

    /// As it is pinned. None once it is closed, when its tab goes too.
    fn pr<'a>(&self, cx: &'a App) -> Option<&'a PrAttachment> {
        self.store.read(cx).open_prs().iter().find(|pr| pr.number == self.number)
    }

    fn render_lead(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(error) = &self.error {
            let retry = cx.listener(|this, _, window, cx| {
                this.shown = None;
                this.reload(window, cx);
            });
            return load_error("the diff", error, retry, cx);
        }
        if self.stack.read(cx).len() == 0 { loading(cx) } else { div().into_any_element() }
    }
}

impl TabView for PrTab {
    /// The diff between two commits is always the same, so it is read again only for others.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pins) = self.pr(cx).map(|pr| (pr.base_sha.clone(), pr.head_sha.clone())) else { return };
        if self.shown.as_ref() == Some(&pins) {
            return;
        }
        self.shown = Some(pins);
        let request = self.store.read(cx).api.git_diff(&self.agent, &DiffOf::Pr(self.number), None);
        self.request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.request = None;
                this.error = None;
                match result {
                    Ok(Revalidated::Changed { value, .. }) => {
                        this.stack.update(cx, |stack, cx| stack.show(value, true, window, cx));
                    }
                    Ok(Revalidated::Unchanged) => {}
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Pins the pull request to its latest commits.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = self.store.read(cx).api.refresh_pr(&self.agent, self.number);
        self.request = Some(cx.spawn_in(window, async move |this, cx| {
            let result = request.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.request = None;
                // The store tells of the new commits.
                if let Err(error) = result {
                    show_error(visible(format!("Couldn't refresh the PR: {error}")), window, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn is_busy(&self) -> bool {
        self.request.is_some()
    }
}

impl Render for PrTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let pr = self.pr(cx);
        let number = look.mono(div()).text_size(MICRO);
        let number = number.when_some(pr, |number, pr| number.text_color(look.pr_state(pr.state)));
        let title = pr.map(|pr| visible(pr.title.clone()));
        let title = div().min_w_0().truncate().children(title);
        let header = h_flex()
            .flex_none()
            .h(HEADER)
            .px_3()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .text_size(MICRO)
            .child(number.child(format!("#{}", self.number)))
            .child(title);
        v_flex().size_full().child(header).child(div().flex_1().min_h_0().w_full().child(self.stack.clone()))
    }
}
