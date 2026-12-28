//! What opens the review of a conversation: a reference to lines or to a pull request, and a sent message
//! that names some. A port of `packages/web/src/features/review/open-reference.ts`. These are methods of
//! the store, as they need its conversation, its requests and its pull requests.

use gpui_kit::{AsyncApp, Context, WeakEntity};
use pi_code_client::protocol::PrAttachment;
use pi_code_client::refs::CodeRef;

use super::{OpenFailed, Tab};
use crate::store::Store;

/// How the open of one of several pull requests went.
enum Opened {
    Yes,
    /// The number isn't a pull request's.
    NotOne,
    /// For a reason that the others would fail for too.
    Failed,
}

impl Store {
    /// Shows the lines that `reference` names, in the pane of the open conversation.
    pub fn open_reference(&mut self, reference: CodeRef, cx: &mut Context<Self>) {
        let Some(agent) = self.open_id() else { return };
        let CodeRef { path, start, end, rev } = reference;
        self.review.update(cx, |review, cx| {
            review.open_file(&agent, path, Some(start..=end), rev, cx);
            review.open_pane(&agent, None, cx);
        });
    }

    /// Shows the changes in the pane of the open conversation.
    pub fn open_changes(&mut self, cx: &mut Context<Self>) {
        self.open_tab(Tab::Changes, cx);
    }

    /// Shows the tab in the pane of the open conversation.
    pub fn open_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if let Some(agent) = self.open_id() {
            self.review.update(cx, |review, cx| review.open_pane(&agent, Some(tab), cx));
        }
    }

    /// Shows the search for a file in the pane of the open conversation, with the focus in it.
    pub fn search_files(&mut self, cx: &mut Context<Self>) {
        if let Some(agent) = self.open_id() {
            self.review.update(cx, |review, cx| review.search_files(&agent, cx));
        }
    }

    /// Opens the pane of the open conversation, or closes it.
    pub fn toggle_review(&mut self, cx: &mut Context<Self>) {
        if let Some(agent) = self.session().map(|session| session.agent.id.clone()) {
            self.review.update(cx, |review, cx| review.toggle_pane(&agent, cx));
        }
    }

    /// Shows the pull request in the pane of the open conversation. One that isn't open there is opened
    /// meanwhile; if it can't be, its tab goes and `OpenFailed` says why.
    pub fn open_pr(&mut self, number: u32, cx: &mut Context<Self>) {
        let Some(agent) = self.open_id() else { return };
        let is_open = self.open_prs().iter().any(|pr| pr.number == number)
            || self.review.read(cx).of(&agent).opening.contains(&number);
        self.review.update(cx, |review, cx| {
            if !is_open {
                review.add_opening(&agent, &[number], cx);
            }
            review.open_pane(&agent, Some(Tab::Pr(number)), cx);
        });
        if is_open {
            return;
        }
        let session = self.session_file(&agent).map(str::to_owned);
        let request = self.api.open_pr(&agent, number);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                let failure = match result {
                    Ok(pr) => {
                        this.add_opened(&agent, session.as_deref(), pr, cx);
                        None
                    }
                    Err(error) => Some(format!("Couldn't open #{number}: {error}")),
                };
                this.review.update(cx, |review, cx| {
                    review.remove_opening(&agent, &[number], cx);
                    if let Some(failure) = failure {
                        cx.emit(OpenFailed(failure));
                    }
                });
            });
        })
        .detach();
    }

    /// Opens the pull requests that a message names (`prs_named`), once the server has the message. It was
    /// sent to the agent's session `session`.
    ///
    /// The pane shows the last one at once, or if it can't be opened the last one that was. Unless `shows_pane`
    /// is set it isn't opened for that, and one that is open stays on its tab. They are opened in turn, those already open too. Nothing tells of a failure, as the message says what it
    /// says: a number that isn't a pull request's is skipped, and any other failure ends it. The server
    /// opens them in the session that the agent has by then, so when that is another one the rest is
    /// dropped.
    pub fn open_sent_prs(
        &mut self,
        agent: String,
        session: Option<String>,
        numbers: Vec<u32>,
        shows_pane: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(last) = numbers.last().copied() else { return };
        self.review.update(cx, |review, cx| {
            review.add_opening(&agent, &numbers, cx);
            if shows_pane {
                review.open_pane(&agent, Some(Tab::Pr(last)), cx);
            } else if !review.of(&agent).pane_open {
                review.set_tab(&agent, Tab::Pr(last), cx);
            }
        });
        cx.spawn(async move |this, cx| {
            let opened = open_in_turn(&this, &agent, session.as_deref(), &numbers, cx).await;
            let _ = this.update(cx, |this, cx| {
                let has_moved = this.session_file(&agent) != session.as_deref();
                this.review.update(cx, |review, cx| {
                    review.remove_opening(&agent, &numbers, cx);
                    // Unless another tab was picked since.
                    if let Some(opened) =
                        opened.filter(|_| !has_moved && review.of(&agent).tab == Tab::Pr(last))
                    {
                        review.set_tab(&agent, Tab::Pr(opened), cx);
                    }
                });
            });
        })
        .detach();
    }

    fn open_id(&self) -> Option<String> {
        self.conversation.as_ref().map(|conversation| conversation.agent_id.clone())
    }

    /// Adds a pull request that was asked for when the agent had the session `session`. If it has another
    /// one, the stream says where the server opened it.
    fn add_opened(&mut self, agent: &str, session: Option<&str>, pr: PrAttachment, cx: &mut Context<Self>) {
        if let Some(session) = session.filter(|_| self.session_file(agent) == session) {
            self.add_pr(session, pr, cx);
        }
    }
}

/// Opens the pull requests one after the other, for as long as the agent has the session `session`.
/// Returns the last one opened.
async fn open_in_turn(
    store: &WeakEntity<Store>,
    agent: &str,
    session: Option<&str>,
    numbers: &[u32],
    cx: &mut AsyncApp,
) -> Option<u32> {
    let mut last = None;
    for number in numbers.iter().copied() {
        let request = store.read_with(cx, |store, _| {
            (store.session_file(agent) == session).then(|| store.api.open_pr(agent, number))
        });
        let Ok(Some(request)) = request else { break };
        let result = request.await;
        let opened = store.update(cx, |store, cx| {
            let opened = match result {
                Ok(pr) => {
                    store.add_opened(agent, session, pr, cx);
                    Opened::Yes
                }
                Err(error) if error.code() == Some("pr_not_found") => Opened::NotOne,
                Err(_) => Opened::Failed,
            };
            store.review.update(cx, |review, cx| review.remove_opening(agent, &[number], cx));
            opened
        });
        match opened {
            Ok(Opened::Yes) => last = Some(number),
            Ok(Opened::NotOne) => {}
            Ok(Opened::Failed) | Err(_) => break,
        }
    }
    last
}
