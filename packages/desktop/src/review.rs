//! The review of each conversation: whether its pane is open, on which tab, and what the tabs show. A port
//! of `packages/web/src/features/review/review-state.ts`. `review/opening.rs` has what opens them.
//!
//! An entity of its own, reached as `store.review`: a streamed word changes nothing here, so a view can
//! observe it, or listen to `ReviewChanged` for a part of it. Open panes and their tabs are written to a
//! file as they change, as is the size of the text of diffs, one for the app. The rest lasts as long as
//! the app.

mod opening;

use std::collections::{BTreeSet, HashMap};
use std::ops::RangeInclusive;
use std::path::PathBuf;

use gpui_kit::{App, Context, EventEmitter, Pixels, px};
use pi_code_client::log;
use pi_code_client::protocol::PrAttachment;
use pi_code_client::refs::pr_ref_numbers;
use serde::{Deserialize, Serialize};

use crate::data_dir;
use crate::slash::split_skill_command;

/// The sizes the text of diffs can have, in pixels.
const FONT_SIZES: [u32; 5] = [11, 12, 13, 14, 16];
const DEFAULT_FONT_SIZE: u32 = 13;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Tab {
    #[default]
    Changes,
    Files,
    /// The branches of the session.
    Tree,
    /// The pull request with this number.
    Pr(u32),
}

impl Tab {
    /// As it is written. One that this build doesn't know reads as Changes.
    fn read(name: &str) -> Self {
        let number = |name: &str| name.strip_prefix("pr:")?.parse().ok();
        match name {
            "files" => Self::Files,
            "tree" => Self::Tree,
            _ => number(name).map_or(Self::Changes, Self::Pr),
        }
    }

    fn name(self) -> String {
        match self {
            Self::Changes => "changes".into(),
            Self::Files => "files".into(),
            Self::Tree => "tree".into(),
            Self::Pr(number) => format!("pr:{number}"),
        }
    }
}

/// What the Changes tab compares.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DiffMode {
    /// What the branch changed since it left `base`, instead of what isn't committed.
    pub branch: bool,
    /// The branch chosen; until one is, the repository's default applies.
    pub base: Option<String>,
    /// Of a branch, also what isn't committed.
    pub uncommitted: bool,
}

/// Lines to mark and scroll to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Target {
    pub start: u32,
    pub end: u32,
    /// Another one each time lines are opened: the same ones are scrolled to again.
    pub nonce: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenFile {
    pub path: String,
    /// The commit to read it from; None for the file on disk.
    pub rev: Option<String>,
    pub target: Option<Target>,
}

/// What the Files tab shows: the file, else the search.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Files {
    pub query: String,
    pub open: Option<OpenFile>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReviewState {
    pub pane_open: bool,
    /// The one picked last, which may be gone: `tab_of` says which one to show.
    pub tab: Tab,
    pub diff: DiffMode,
    pub files: Files,
    /// The branch points of the session's tree whose branches are hidden, by entry.
    pub collapsed: BTreeSet<String>,
    /// The pull requests being opened, in the order they were asked for.
    pub opening: Vec<u32>,
    /// How many files the Changes tab last listed.
    pub changed_files: Option<usize>,
}

static UNTOUCHED: ReviewState = ReviewState {
    pane_open: false,
    tab: Tab::Changes,
    diff: DiffMode { branch: false, base: None, uncommitted: false },
    files: Files { query: String::new(), open: None },
    collapsed: BTreeSet::new(),
    opening: Vec::new(),
    changed_files: None,
};

impl ReviewState {
    /// The tabs of the pane, in order: `prs` are those open in the conversation.
    pub fn tabs(&self, prs: &[PrAttachment]) -> Vec<Tab> {
        let opening = self.opening.iter().filter(|number| prs.iter().all(|pr| pr.number != **number));
        let numbers = prs.iter().map(|pr| pr.number).chain(opening.copied());
        [Tab::Changes, Tab::Files, Tab::Tree].into_iter().chain(numbers.map(Tab::Pr)).collect()
    }

    /// The tab to show: the one picked, or Changes when its pull request is neither open nor opening.
    /// Outside a repository, Files is in the place of Changes.
    pub fn tab_of(&self, prs: &[PrAttachment], in_repository: bool) -> Tab {
        let tab = Some(self.tab).filter(|tab| self.tabs(prs).contains(tab)).unwrap_or_default();
        if tab == Tab::Changes && !in_repository { Tab::Files } else { tab }
    }
}

/// A message that names more pull requests has none of them opened: a pasted backtrace or changelog can name
/// hundreds, and each is a tab and a call of gh.
const MAX_NAMED: usize = 10;

/// The pull requests to open for a message, as it was typed: those it names, without attached files, and of a
/// skill's command only what follows its name.
pub fn prs_named(typed: &str) -> Vec<u32> {
    let numbers = pr_ref_numbers(split_skill_command(typed).map_or(typed, |(_, args)| args));
    if numbers.len() > MAX_NAMED { Vec::new() } else { numbers }
}

/// A part of a conversation's review.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    /// Whether the pane is open, its tab and the pull requests being opened.
    Pane,
    Diff,
    Files,
    /// Which branches of the session's tree are hidden.
    Tree,
    /// How many files changed.
    Count,
}

/// Something in a conversation's review changed.
pub struct ReviewChanged {
    pub agent: String,
    pub part: Part,
}

/// The text of diffs has another size.
pub struct DiffFontChanged;

/// Something that the user asked for couldn't be opened, for this reason.
pub struct OpenFailed(pub String);

impl EventEmitter<ReviewChanged> for Review {}
impl EventEmitter<DiffFontChanged> for Review {}
impl EventEmitter<OpenFailed> for Review {}

/// What is kept for every server.
#[derive(Default, Deserialize, Serialize)]
struct Preferences {
    #[serde(default)]
    diff_font_size: u32,
}

pub struct Review {
    /// By agent.
    reviews: HashMap<String, ReviewState>,
    /// The tabs of the open panes, by agent, as they are in `file`.
    written: HashMap<String, String>,
    file: Option<PathBuf>,
    font_size: u32,
    preferences: Option<PathBuf>,
    last_nonce: u64,
}

impl Review {
    /// The reviews of the conversations on the server at `origin`.
    pub fn new(origin: &str, cx: &App) -> Self {
        let file = data_dir::file("reviews", origin, cx);
        let written: HashMap<String, String> = file.as_deref().map(data_dir::read).unwrap_or_default();
        let open = |tab: &String| ReviewState { pane_open: true, tab: Tab::read(tab), ..Default::default() };
        let preferences = data_dir::app_file("preferences", cx);
        let Preferences { diff_font_size } = preferences.as_deref().map(data_dir::read).unwrap_or_default();
        Self {
            reviews: written.iter().map(|(agent, tab)| (agent.clone(), open(tab))).collect(),
            written,
            file,
            font_size: Some(diff_font_size)
                .filter(|size| FONT_SIZES.contains(size))
                .unwrap_or(DEFAULT_FONT_SIZE),
            preferences,
            last_nonce: 0,
        }
    }

    pub fn of(&self, agent: &str) -> &ReviewState {
        self.reviews.get(agent).unwrap_or(&UNTOUCHED)
    }

    /// Changes a review, and tells which parts became other ones.
    fn update(&mut self, agent: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut ReviewState)) {
        let before = self.of(agent).clone();
        let mut review = before.clone();
        change(&mut review);
        if review == before {
            return;
        }
        let pane = |review: &ReviewState| (review.pane_open, review.tab, review.opening.clone());
        for (part, changed) in [
            (Part::Pane, pane(&review) != pane(&before)),
            (Part::Diff, review.diff != before.diff),
            (Part::Files, review.files != before.files),
            (Part::Tree, review.collapsed != before.collapsed),
            (Part::Count, review.changed_files != before.changed_files),
        ] {
            if changed {
                cx.emit(ReviewChanged { agent: agent.to_owned(), part });
            }
        }
        cx.notify();
        self.reviews.insert(agent.to_owned(), review);
        self.save();
    }

    /// Opens the pane, on `tab` or on the one it had.
    pub fn open_pane(&mut self, agent: &str, tab: Option<Tab>, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| {
            review.pane_open = true;
            review.tab = tab.unwrap_or(review.tab);
        });
    }

    /// Closes the pane, if it is open.
    pub fn close_pane(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.pane_open = false);
    }

    pub fn toggle_pane(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.pane_open = !review.pane_open);
    }

    /// Opens the pane on `tab`, or closes it when it shows that one, or the one in its place outside a
    /// repository. `prs` are those open in the conversation.
    pub fn toggle_tab(
        &mut self,
        agent: &str,
        tab: Tab,
        prs: &[PrAttachment],
        in_repository: bool,
        cx: &mut Context<Self>,
    ) {
        self.update(agent, cx, |review| {
            let shown = review.tab_of(prs, in_repository);
            review.tab = tab;
            review.pane_open = !(review.pane_open && review.tab_of(prs, in_repository) == shown);
        });
    }

    pub fn set_tab(&mut self, agent: &str, tab: Tab, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.tab = tab);
    }

    /// Goes to Changes if the conversation is on `tab`, whose pull request was closed.
    pub fn leave_tab(&mut self, agent: &str, tab: Tab, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| {
            if review.tab == tab {
                review.tab = Tab::Changes;
            }
        });
    }

    pub fn set_diff_mode(&mut self, agent: &str, change: impl FnOnce(&mut DiffMode), cx: &mut Context<Self>) {
        self.update(agent, cx, |review| change(&mut review.diff));
    }

    /// Takes note of how many files the Changes tab lists, which the header of the conversation shows. None
    /// while it has no diff.
    pub fn set_changed_files(&mut self, agent: &str, count: Option<usize>, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.changed_files = count);
    }

    /// Shows the file in the Files tab, as committed in `rev` if that is given, with `lines` marked.
    pub fn open_file(
        &mut self,
        agent: &str,
        path: String,
        lines: Option<RangeInclusive<u32>>,
        rev: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.last_nonce += 1;
        let nonce = self.last_nonce;
        let target = lines.map(|lines| Target { start: *lines.start(), end: *lines.end(), nonce });
        self.update(agent, cx, |review| {
            review.tab = Tab::Files;
            review.files.open = Some(OpenFile { path, rev, target });
        });
    }

    /// Goes back from the file to the search.
    pub fn close_file(&mut self, agent: &str, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.files.open = None);
    }

    pub fn set_query(&mut self, agent: &str, query: String, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.files.query = query);
    }

    /// Hides the branches of the session's tree that hang from the entry, or shows them again.
    pub fn toggle_branches(&mut self, agent: &str, entry: &str, cx: &mut Context<Self>) {
        self.update(agent, cx, |review| {
            if !review.collapsed.remove(entry) {
                review.collapsed.insert(entry.to_owned());
            }
        });
    }

    fn add_opening(&mut self, agent: &str, numbers: &[u32], cx: &mut Context<Self>) {
        self.update(agent, cx, |review| {
            for number in numbers {
                if !review.opening.contains(number) {
                    review.opening.push(*number);
                }
            }
        });
    }

    fn remove_opening(&mut self, agent: &str, numbers: &[u32], cx: &mut Context<Self>) {
        self.update(agent, cx, |review| review.opening.retain(|number| !numbers.contains(number)));
    }

    /// Forgets the conversations `keep` rejects.
    pub fn prune(&mut self, keep: impl Fn(&str) -> bool) {
        self.reviews.retain(|agent, _| keep(agent));
        self.save();
    }

    /// The size of the text of diffs and files.
    pub fn diff_font_size(&self) -> Pixels {
        px(self.font_size as f32)
    }

    fn next_font_size(&self, larger: bool) -> Option<u32> {
        let mut sizes = FONT_SIZES.into_iter();
        if larger {
            sizes.find(|size| *size > self.font_size)
        } else {
            sizes.rfind(|size| *size < self.font_size)
        }
    }

    /// Whether there is a size to step to.
    pub fn can_step_diff_font(&self, larger: bool) -> bool {
        self.next_font_size(larger).is_some()
    }

    /// Makes the text of diffs a size larger or smaller.
    pub fn step_diff_font(&mut self, larger: bool, cx: &mut Context<Self>) {
        let Some(size) = self.next_font_size(larger) else { return };
        self.font_size = size;
        cx.emit(DiffFontChanged);
        cx.notify();
        // A failure is only logged: the next step writes it again.
        if let Some(file) = &self.preferences
            && let Err(error) = data_dir::write(file, &Preferences { diff_font_size: size })
        {
            log::error(format_args!("preferences: {error}"));
        }
    }

    /// Writes the open panes, unless the file has them so. A failure is only logged: the next change
    /// writes them again.
    fn save(&mut self) {
        let open = self.reviews.iter().filter(|(_, review)| review.pane_open);
        let open: HashMap<String, String> =
            open.map(|(agent, review)| (agent.clone(), review.tab.name())).collect();
        if let Some(file) = self.file.as_ref().filter(|_| open != self.written) {
            match data_dir::write(file, &open) {
                Ok(()) => self.written = open,
                Err(error) => log::error(format_args!("reviews: {error}")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::rc::Rc;

    use gpui_kit::{AppContext as _, Entity, TestAppContext};
    use pi_code_client::protocol::PrState;

    use super::*;
    use crate::data_dir::TestDir;

    const ORIGIN: &str = "http://localhost:1";

    fn review(cx: &mut TestAppContext) -> Entity<Review> {
        cx.new(|cx| Review::new(ORIGIN, cx))
    }

    fn pr(number: u32) -> PrAttachment {
        let text = String::new;
        PrAttachment {
            repo: text(),
            number,
            title: text(),
            body: text(),
            url: text(),
            state: PrState::Open,
            base_ref_name: text(),
            head_ref_name: text(),
            base_sha: text(),
            head_sha: text(),
            remote_head_sha: text(),
        }
    }

    #[test]
    fn the_tabs_are_the_open_pull_requests_then_those_being_opened() {
        let state = |tab, opening: &[u32]| ReviewState { tab, opening: opening.into(), ..Default::default() };
        let prs = [pr(12), pr(7)];
        let fixed = [Tab::Changes, Tab::Files, Tab::Tree];
        assert_eq!(state(Tab::Changes, &[]).tabs(&[]), fixed);
        let tabs = [Tab::Changes, Tab::Files, Tab::Tree, Tab::Pr(12), Tab::Pr(7), Tab::Pr(3)];
        assert_eq!(state(Tab::Changes, &[3, 12]).tabs(&prs), tabs);

        assert_eq!(state(Tab::Files, &[]).tab_of(&[], true), Tab::Files);
        assert_eq!(state(Tab::Pr(12), &[]).tab_of(&prs, true), Tab::Pr(12));
        assert_eq!(state(Tab::Pr(3), &[3]).tab_of(&[], true), Tab::Pr(3), "being opened");
        assert_eq!(state(Tab::Pr(3), &[]).tab_of(&prs, true), Tab::Changes, "closed");
        // Outside a repository.
        assert_eq!(state(Tab::Changes, &[]).tab_of(&[], false), Tab::Files);
        assert_eq!(state(Tab::Pr(3), &[]).tab_of(&[], false), Tab::Files);
        assert_eq!(state(Tab::Files, &[]).tab_of(&[], false), Tab::Files);
    }

    #[test]
    fn a_skills_name_names_no_pull_request() {
        assert_eq!(prs_named("Compare #8 with #7, then #8"), [8, 7]);
        assert_eq!(prs_named("/skill:review-#3 check #4"), [4]);
        assert!(prs_named("/skill:review-#3").is_empty());
        assert_eq!(prs_named("/commit #5"), [5]);
    }

    #[test]
    fn a_message_that_names_many_pull_requests_opens_none() {
        let frames = |count| (1..=count).map(|ix| format!("#{ix} main at a.c:3\n")).collect::<String>();
        assert_eq!(prs_named(&frames(10).repeat(2)).len(), 10);
        assert!(prs_named(&frames(11)).is_empty());
    }

    #[gpui::test]
    fn a_change_concerns_one_conversation_and_tells_its_parts(cx: &mut TestAppContext) {
        let review = review(cx);
        let told = Rc::new(RefCell::new(Vec::new()));
        let _listening = cx.update(|cx| {
            let told = told.clone();
            cx.subscribe(&review, move |_, ReviewChanged { agent, part }, _| {
                told.borrow_mut().push((agent.clone(), *part));
            })
        });
        let change = |cx: &mut TestAppContext, change: &dyn Fn(&mut Review, &mut Context<Review>)| {
            review.update(cx, change);
            let told = told.take();
            assert!(told.iter().all(|(agent, _)| agent == "a"));
            let state = review.read_with(cx, |review, _| review.of("a").clone());
            (state, told.into_iter().map(|(_, part)| part).collect::<Vec<_>>())
        };

        let (state, told) = change(cx, &|review, cx| review.set_tab("a", Tab::Files, cx));
        assert_eq!((state.tab, state.pane_open, told), (Tab::Files, false, vec![Part::Pane]));
        let (state, told) = change(cx, &|review, cx| review.open_pane("a", None, cx));
        assert_eq!((state.tab, state.pane_open, told), (Tab::Files, true, vec![Part::Pane]));
        assert!(change(cx, &|review, cx| review.open_pane("a", None, cx)).1.is_empty(), "nothing changed");
        let (state, _) = change(cx, &|review, cx| review.open_pane("a", Some(Tab::Changes), cx));
        assert_eq!((state.tab, state.pane_open), (Tab::Changes, true));
        assert!(!change(cx, &|review, cx| review.toggle_pane("a", cx)).0.pane_open);
        assert!(change(cx, &|review, cx| review.close_pane("a", cx)).1.is_empty(), "it is closed");

        let (state, told) = change(cx, &|review, cx| review.set_changed_files("a", Some(3), cx));
        assert_eq!((state.changed_files, told), (Some(3), vec![Part::Count]));

        let (_, told) = change(cx, &|review, cx| review.set_diff_mode("a", |diff| diff.branch = true, cx));
        assert_eq!(told, [Part::Diff]);
        let base = |diff: &mut DiffMode| diff.base = Some("dev".into());
        let (state, _) = change(cx, &|review, cx| review.set_diff_mode("a", base, cx));
        assert_eq!(state.diff, DiffMode { branch: true, base: Some("dev".into()), uncommitted: false });

        change(cx, &|review, cx| review.set_query("a", "gitts".into(), cx));
        let open = |review: &mut Review, cx: &mut Context<Review>| {
            review.open_file("a", "src/a.ts".into(), Some(3..=4), None, cx);
        };
        let (state, told) = change(cx, &open);
        assert_eq!((state.tab, told), (Tab::Files, vec![Part::Pane, Part::Files]));
        let first = state.files.open.unwrap().target.unwrap();
        assert_eq!((first.start, first.end), (3, 4));
        let (state, told) = change(cx, &open);
        assert_ne!(state.files.open.unwrap().target.unwrap().nonce, first.nonce, "scrolled to again");
        assert_eq!(told, [Part::Files]);
        let rev = Some("3f2a9c1".to_owned());
        let (state, _) =
            change(cx, &|review, cx| review.open_file("a", "src/b.ts".into(), None, rev.clone(), cx));
        let file = OpenFile { path: "src/b.ts".into(), rev: rev.clone(), target: None };
        assert_eq!(state.files, Files { query: "gitts".into(), open: Some(file) });
        let (state, _) = change(cx, &|review, cx| review.close_file("a", cx));
        assert_eq!(state.files, Files { query: "gitts".into(), open: None });

        let (state, told) = change(cx, &|review, cx| review.toggle_branches("a", "e1", cx));
        assert_eq!((state.collapsed.contains("e1"), told), (true, vec![Part::Tree]));
        assert!(change(cx, &|review, cx| review.toggle_branches("a", "e1", cx)).0.collapsed.is_empty());

        review.read_with(cx, |review, _| assert_eq!(review.of("b"), &ReviewState::default()));
    }

    #[gpui::test]
    fn toggling_a_tab_closes_the_pane_that_shows_it(cx: &mut TestAppContext) {
        review(cx).update(cx, |review, cx| {
            let mut toggle_in = |review: &mut Review, tab, prs: &[PrAttachment], in_repository| {
                review.toggle_tab("a", tab, prs, in_repository, cx);
                (review.of("a").pane_open, review.of("a").tab)
            };
            // Outside a repository Files is in the place of Changes.
            assert_eq!(toggle_in(review, Tab::Changes, &[], false), (true, Tab::Changes));
            assert_eq!(toggle_in(review, Tab::Changes, &[], false), (false, Tab::Changes));
            assert_eq!(toggle_in(review, Tab::Files, &[], false), (true, Tab::Files));
            assert_eq!(toggle_in(review, Tab::Changes, &[], false), (false, Tab::Changes));
            let mut toggle =
                |review: &mut Review, tab, prs: &[PrAttachment]| toggle_in(review, tab, prs, true);
            assert_eq!(toggle(review, Tab::Files, &[]), (true, Tab::Files));
            assert_eq!(toggle(review, Tab::Changes, &[]), (true, Tab::Changes));
            assert_eq!(toggle(review, Tab::Changes, &[]), (false, Tab::Changes));
            assert_eq!(toggle(review, Tab::Pr(7), &[pr(7)]), (true, Tab::Pr(7)));
            assert_eq!(toggle(review, Tab::Changes, &[pr(7)]), (true, Tab::Changes));
            // The tab of a closed pull request shows Changes.
            assert_eq!(toggle(review, Tab::Pr(7), &[pr(7)]), (true, Tab::Pr(7)));
            assert_eq!(toggle(review, Tab::Changes, &[]), (false, Tab::Changes));
        });
    }

    #[gpui::test]
    fn a_closed_pull_request_leaves_its_tab(cx: &mut TestAppContext) {
        review(cx).update(cx, |review, cx| {
            review.open_pane("a", Some(Tab::Pr(7)), cx);
            review.leave_tab("a", Tab::Pr(12), cx);
            assert_eq!(review.of("a").tab, Tab::Pr(7));
            review.leave_tab("a", Tab::Pr(7), cx);
            assert_eq!((review.of("a").tab, review.of("a").pane_open), (Tab::Changes, true));
        });
    }

    #[gpui::test]
    fn open_panes_are_kept_with_their_tab_across_restarts(cx: &mut TestAppContext) {
        let _folder = TestDir::new("reviews-restart", cx);
        review(cx).update(cx, |review, cx| {
            review.open_pane("a", Some(Tab::Files), cx);
            review.set_query("a", "gitts".into(), cx);
            review.open_pane("b", Some(Tab::Pr(12)), cx);
            review.add_opening("b", &[12], cx);
            review.open_pane("closed", None, cx);
            review.toggle_pane("closed", cx);
            review.set_tab("never open", Tab::Files, cx);
        });
        review(cx).update(cx, |review, _| {
            let open = |tab| ReviewState { pane_open: true, tab, ..Default::default() };
            assert_eq!(review.of("a"), &open(Tab::Files));
            assert_eq!(review.of("b"), &open(Tab::Pr(12)));
            assert_eq!(review.reviews.len(), 2);
            review.prune(|agent| agent == "b");
        });
        review(cx).read_with(cx, |review, _| {
            assert!(!review.of("a").pane_open);
            assert!(review.of("b").pane_open);
        });
        // Another server's conversations are its own.
        cx.new(|cx| Review::new("http://localhost:2", cx))
            .read_with(cx, |review, _| assert!(review.reviews.is_empty()));
    }

    #[gpui::test]
    fn a_tab_that_this_build_does_not_know_reads_as_changes(cx: &mut TestAppContext) {
        let _folder = TestDir::new("reviews-unknown", cx);
        let file = cx.update(|cx| data_dir::file("reviews", ORIGIN, cx)).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, r#"{ "a": "outline", "b": "pr:x", "c": "pr:12", "d": "" }"#).unwrap();
        review(cx).read_with(cx, |review, _| {
            let shown = |agent| (review.of(agent).pane_open, review.of(agent).tab);
            assert_eq!(["a", "b", "d"].map(shown), [(true, Tab::Changes); 3]);
            assert_eq!(shown("c"), (true, Tab::Pr(12)));
        });
        fs::write(&file, "{nope").unwrap();
        review(cx).read_with(cx, |review, _| assert!(review.reviews.is_empty()));
    }

    #[gpui::test]
    fn the_text_of_diffs_has_one_size_for_every_server(cx: &mut TestAppContext) {
        let _folder = TestDir::new("reviews-font", cx);
        review(cx).update(cx, |review, cx| {
            assert_eq!(review.diff_font_size(), px(13.));
            for expected in [14., 16., 16.] {
                review.step_diff_font(true, cx);
                assert_eq!(review.diff_font_size(), px(expected));
            }
            assert!(!review.can_step_diff_font(true));
        });
        cx.new(|cx| Review::new("http://localhost:2", cx)).update(cx, |review, cx| {
            assert_eq!(review.diff_font_size(), px(16.));
            for _ in 0..5 {
                review.step_diff_font(false, cx);
            }
            assert_eq!((review.diff_font_size(), review.can_step_diff_font(false)), (px(11.), false));
        });
        let file = cx.update(|cx| data_dir::app_file("preferences", cx)).unwrap();
        fs::write(file, r#"{ "diff_font_size": 200 }"#).unwrap();
        review(cx).read_with(cx, |review, _| assert_eq!(review.diff_font_size(), px(13.)));
    }
}
