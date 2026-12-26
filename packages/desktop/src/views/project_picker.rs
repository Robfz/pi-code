//! The dialog that starts a conversation: the known projects, those of a repository with worktrees together, and
//! any folder by its path.

mod groups;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::api::Api;
use pi_code_client::overview::{Recency, base_name};
use pi_code_client::protocol::DirSuggestion;

use self::groups::{Entry, Place, Project, Repository};
use super::clock::now_ms;
use super::{error_text, worktree_dialogs};
use crate::format::relative_time;
use crate::store::Store;
use crate::visible::{visible, visible_lines};

const COMPLETION_DEBOUNCE: Duration = Duration::from_millis(250);

pub struct ProjectPicker {
    store: Entity<Store>,
    command: Entity<CommandState>,
    dialog: Option<DialogId>,
    /// None while loading. Their groups most recently prompted first.
    projects: Option<Vec<Entry>>,
    /// Folders completing the typed path, or the previous one until the server answers.
    folders: Vec<DirSuggestion>,
    error: Option<SharedString>,
    /// A conversation is starting; nothing else can be picked.
    starting: bool,
    completion: Task<()>,
    /// Whether the clicks in a row that go on began in here.
    is_clicked: bool,
    /// The rows as they were last drawn, which is what the indices of the list are about, and what was typed
    /// then.
    shown: (SharedString, Rc<Choices>),
}

/// The groups of rows, with their labels.
type Choices = Vec<(Option<&'static str>, Vec<Choice>)>;

/// What a row does when picked.
#[derive(Clone)]
enum Choice {
    /// Starts a conversation in the folder.
    Start(String),
    /// Completes the path with the folder.
    Complete(DirSuggestion),
    Project(Project),
    /// Heads the projects of a repository, and can't be picked.
    Repository(Repository),
}

impl Choice {
    /// Whether picking either does the same.
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Start(path), Self::Start(other)) => path == other,
            (Self::Complete(folder), Self::Complete(other)) => folder.path == other.path,
            (Self::Project(project), Self::Project(other)) => project.summary.cwd == other.summary.cwd,
            (Self::Repository(repository), Self::Repository(other)) => repository.path == other.path,
            _ => false,
        }
    }
}

fn at(choices: &Choices, ix: IndexPath) -> Option<&Choice> {
    choices.get(ix.section)?.1.get(ix.row)
}

impl ProjectPicker {
    /// The button that opens it.
    pub fn button(id: &'static str, store: Entity<Store>) -> Button {
        Button::new(id)
            .outline()
            .small()
            .icon(IconName::Plus)
            .label("New conversation")
            .on_click(move |_, window, cx| Self::open(store.clone(), window, cx))
    }

    pub fn open(store: Entity<Store>, window: &mut Window, cx: &mut App) {
        let picker = cx.new(|cx| Self::new(store, window, cx));
        let focus = Cell::new(true);
        let id = window.open_dialog(cx, {
            let picker = picker.clone();
            move |dialog, window, cx| {
                if focus.replace(false) {
                    picker.read(cx).command.focus_handle(cx).focus(window, cx);
                }
                dialog.title("New conversation").w(px(640.)).child(picker.clone())
            }
        });
        picker.update(cx, |picker, _| picker.dialog = Some(id));
    }

    fn new(store: Entity<Store>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let request = store.read(cx).api.list_projects();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                let projects = result.unwrap_or_else(|error| {
                    this.error = Some(visible_lines(&error.to_string()));
                    Vec::new()
                });
                this.projects = Some(groups::entries(projects));
                cx.notify();
            })
        })
        .detach();
        let command = cx.new(|cx| CommandState::new(window, cx));
        let mut picker = Self {
            store,
            command,
            dialog: None,
            projects: None,
            folders: Vec::new(),
            error: None,
            starting: false,
            completion: Task::ready(()),
            is_clicked: false,
            shown: Default::default(),
        };
        picker.complete("~/".into(), cx);
        picker
    }

    /// Asks for the folders starting with `prefix`.
    fn complete(&mut self, prefix: String, cx: &mut Context<Self>) {
        let api = self.store.read(cx).api.clone();
        self.completion = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COMPLETION_DEBOUNCE).await;
            let result = api.list_dirs(&prefix).await;
            let _ = this.update(cx, |this, cx| {
                this.folders = result.unwrap_or_else(|error| {
                    this.error = Some(visible_lines(&error.to_string()));
                    Vec::new()
                });
                cx.notify();
            });
        });
    }

    fn on_query(&mut self, query: &str, cx: &mut Context<Self>) {
        self.error = None;
        let query = query.trim();
        if query.is_empty() || is_path(query) {
            self.complete(if query.is_empty() { "~/".into() } else { query.into() }, cx);
        }
        cx.notify();
    }

    /// The groups of rows for what is typed: a path is completed, other text filters the projects.
    fn choices(&self, cx: &App) -> Choices {
        let query = self.command.read(cx).query(cx);
        let query = query.trim();
        let matching = query.to_lowercase();
        let is_match =
            |project: &&Project| is_path(query) || project.summary.cwd.to_lowercase().contains(&matching);
        let mut projects = Vec::new();
        for entry in self.projects.iter().flatten() {
            let mut found = entry.projects.iter().filter(is_match).peekable();
            let repository = entry.repository.as_ref().filter(|_| found.peek().is_some());
            projects.extend(repository.cloned().map(Choice::Repository));
            projects.extend(found.cloned().map(Choice::Project));
        }
        let folders = || self.folders.iter().cloned().map(Choice::Complete).collect();
        if is_path(query) {
            vec![
                (None, vec![Choice::Start(normalize(query).into())]),
                (Some("Folders"), folders()),
                (Some("Recent projects"), projects),
            ]
        } else if query.is_empty() && self.projects.is_some() {
            vec![(Some("Recent projects"), projects), (Some("Folders"), folders())]
        } else {
            vec![(Some("Recent projects"), projects)]
        }
    }

    fn pick(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        match choice {
            Choice::Start(path) => self.start(path, window, cx),
            Choice::Project(project) => self.start(project.summary.cwd, window, cx),
            Choice::Complete(folder) => {
                let path = format!("{}/", normalize(&folder.path));
                self.command.update(cx, |command, cx| command.set_query(path, window, cx));
            }
            Choice::Repository(_) => {}
        }
    }

    /// Takes the rows that are about to be drawn. The list keeps the place of its highlight, so when other rows
    /// came for the same text it is put back on the row it was on, or on none when that is gone.
    fn show(&mut self, choices: Choices, window: &mut Window, cx: &mut Context<Self>) -> Rc<Choices> {
        let command = self.command.read(cx);
        let (highlighted, query) = (command.selected_index(), command.query(cx));
        let choices = Rc::new(choices);
        let (before, shown) = std::mem::replace(&mut self.shown, (query.clone(), choices.clone()));
        if let Some(ix) = highlighted.filter(|_| before == query)
            && let Some(choice) = at(&shown, ix)
            && !at(&choices, ix).is_some_and(|other| other.is(choice))
        {
            let place = choices.iter().enumerate().find_map(|(section, (_, choices))| {
                let row = choices.iter().position(|other| other.is(choice))?;
                Some(IndexPath::new(row).section(section))
            });
            // Once the list has the rows.
            cx.defer_in(window, move |this, window, cx| {
                this.command.update(cx, |command, cx| command.set_selected_index(place, window, cx));
            });
        }
        choices
    }

    fn start(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.starting {
            return;
        }
        self.starting = true;
        self.error = None;
        self.command.update(cx, |command, cx| command.set_loading(true, window, cx));
        cx.notify();
        let store = self.store.clone();
        cx.spawn_in(window, async move |this, cx| {
            // Goes on when the dialog is closed meanwhile.
            let result = start_in(&store, &path, cx).await;
            cx.update(|window, cx| match result {
                Ok(()) => {
                    if let Some(id) = this.read_with(cx, |this, _| this.dialog).ok().flatten() {
                        window.close_dialog_by_id(id, cx);
                    }
                }
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        this.starting = false;
                        this.error = Some(visible_lines(&error));
                        this.command.update(cx, |command, cx| command.set_loading(false, window, cx));
                        cx.notify();
                    });
                }
            })
        })
        .detach();
    }

    fn item(&self, choice: Choice, cx: &Context<Self>) -> CommandItem {
        let picker = cx.entity();
        let disabled = self.starting;
        match choice {
            Choice::Start(path) => {
                let label = visible(format!("Start in {path}"));
                CommandItem::new().icon(IconName::Plus).label(label).disabled(disabled)
            }
            Choice::Complete(folder) => {
                let label = visible(base_name(&folder.path).to_owned());
                let path: SharedString = folder.path.into();
                let item = CommandItem::new().label(label.clone()).disabled(disabled);
                item.child(move |_, cx| {
                    let (picker, start) = (picker.clone(), path.clone());
                    row(IconName::Folder, label.clone(), path.clone(), cx)
                        .when(folder.has_sessions, |el| el.child(detail("sessions", cx)))
                        .child(
                            Button::new(SharedString::from(format!("start:{path}")))
                                .ghost()
                                .xsmall()
                                .icon(IconName::ArrowRight)
                                .accessibility_label(format!("Start in {label}"))
                                .tooltip(format!("Start in {label}"))
                                .tab_stop(false)
                                .disabled(disabled)
                                .on_click(move |_, window, cx| {
                                    cx.stop_propagation();
                                    let path = normalize(&start).to_owned();
                                    picker.update(cx, |picker, cx| picker.start(path, window, cx));
                                }),
                        )
                })
            }
            Choice::Project(Project { summary, name, label, place }) => {
                let missing = summary.layout.as_ref().is_some_and(|layout| layout.missing);
                let recency = Recency::new(summary.last_prompt_at.as_deref(), &summary.created_at);
                let icon = match place {
                    Place::Worktree => IconName::GitFork,
                    _ if summary.is_git_repo => IconName::FolderGit2,
                    _ => IconName::Folder,
                };
                let (name, path) = (visible(name), SharedString::from(summary.cwd));
                let count = summary.session_count;
                let is_off = missing || self.store.read(cx).is_being_removed(&path);
                let item = CommandItem::new().label(visible(label)).disabled(disabled || is_off);
                item.child(move |_, cx| {
                    let time = relative_time(recency.at, now_ms());
                    let state = if missing { "missing · " } else { "" };
                    row(icon, name.clone(), path.clone(), cx)
                        .when(is_off, leaves_focus)
                        .when(place == Place::Worktree, |row| {
                            row.ml_2().pl_3().border_l_1().border_color(cx.theme().border)
                        })
                        .child(detail(format!("{state}{count} · {time}"), cx))
                })
            }
            Choice::Repository(Repository { path, label }) => {
                let label = visible(label);
                let item = CommandItem::new().label(label.clone()).disabled(true);
                item.child(move |_, _| {
                    let (picker, path, name) = (picker.clone(), path.clone(), label.clone());
                    let new = Button::new(SharedString::from(format!("worktree:{path}")))
                        .ghost()
                        .xsmall()
                        .icon(IconName::GitBranchPlus)
                        .label("New worktree")
                        .accessibility_label(format!("New worktree in {label}"))
                        .disabled(disabled)
                        .on_click(move |_, window, cx| {
                            let (store, dialog) = picker.update(cx, |picker, _| {
                                picker.is_clicked = false;
                                (picker.store.clone(), picker.dialog)
                            });
                            let (path, name) = (path.clone(), name.clone());
                            worktree_dialogs::open_new_over(dialog, path, name, &store, window, cx);
                        });
                    leaves_focus(h_flex())
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .text_xs()
                        .child(Icon::new(IconName::FolderGit2).small())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(label.clone()),
                        )
                        .child(new)
                })
            }
        }
    }
}

/// An icon, and a name over its path.
fn row(icon: IconName, name: SharedString, path: SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    let path = div().text_xs().text_color(theme.muted_foreground).truncate().child(visible(path));
    h_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(Icon::new(icon).small().text_color(theme.muted_foreground))
        .child(v_flex().flex_1().min_w_0().child(div().truncate().child(name)).child(path))
}

/// A row that can't be picked. A click on it leaves the focus in the search.
fn leaves_focus(row: Div) -> Div {
    row.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

fn detail(text: impl Into<SharedString>, cx: &App) -> Div {
    div().flex_none().text_xs().text_color(cx.theme().muted_foreground).child(text.into())
}

fn is_path(text: &str) -> bool {
    text.starts_with(['/', '~'])
}

/// Without trailing slashes, except for the root.
fn normalize(path: &str) -> &str {
    match path.trim_end_matches('/') {
        "" => "/",
        trimmed => trimmed,
    }
}

/// The absolute path of one that may start with `~`, which only the folder completion resolves: the
/// folder itself, or the parent of any folder in it.
async fn resolve(api: &Api, path: &str) -> Result<String, String> {
    let Some(rest) = path.strip_prefix('~') else { return Ok(path.into()) };
    let list = async |prefix: &str| api.list_dirs(prefix).await.map_err(|error| error.to_string());
    if !rest.is_empty()
        && let Some(dir) = list(path).await?.iter().find(|dir| normalize(&dir.path).ends_with(rest))
    {
        return Ok(normalize(&dir.path).into());
    }
    let children = list(&format!("{path}/")).await?;
    let parent = children.first().and_then(|dir| normalize(&dir.path).rsplit_once('/'));
    parent
        .map(|(parent, _)| parent.to_owned())
        .ok_or_else(|| format!("Can't resolve {path}: pick a folder from the list."))
}

/// Starts a conversation in the folder and shows it. The server refuses a repo's container folder: its main
/// checkout opens instead, with a warning.
async fn start_in(store: &Entity<Store>, path: &str, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let start = async |cwd: &str, cx: &mut AsyncWindowContext| {
        let started = store.update(cx, |store, cx| store.start(cwd, cx));
        Ok::<_, String>(started?.await)
    };
    let api = store.read_with(cx, |store, _| store.api.clone());
    let cwd = resolve(&api, path).await?;
    let Err(error) = start(&cwd, cx).await? else { return Ok(()) };
    let main = error.detail("main").filter(|_| error.code() == Some("container_folder"));
    let Some(main) = main else { return Err(error.to_string()) };
    start(main, cx).await?.map_err(|error| error.to_string())?;
    let warning = format!("{cwd} is a repo's container folder; opening its main checkout, {main}");
    let _ = cx.update(|window, cx| window.push_notification(Notification::warning(visible(warning)), cx));
    Ok(())
}

impl Render for ProjectPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picker = cx.entity();
        let choices = self.choices(cx);
        let choices = self.show(choices, window, cx);
        let shown = choices.clone();
        let mut command = Command::new(&self.command)
            .filterable(false)
            .bordered(false)
            .max_h(px(420.))
            .placeholder("Search projects, or type a path like ~/code/project")
            .on_query({
                let picker = picker.clone();
                move |query, _, cx| picker.update(cx, |picker, cx| picker.on_query(query, cx))
            })
            .on_confirm(move |ix, window, cx| {
                if let Some(choice) = at(&shown, ix).cloned() {
                    picker.update(cx, |picker, cx| picker.pick(choice, window, cx));
                }
            });
        for (label, choices) in &*choices {
            let group = CommandGroup::new().items(choices.iter().map(|choice| self.item(choice.clone(), cx)));
            command = command.group(match label {
                Some(label) => group.label(*label),
                None => group,
            });
        }
        let empty = match &self.projects {
            None => "Loading…",
            Some(projects) if projects.is_empty() => "No projects yet.",
            Some(_) => "No matches.",
        };
        let muted = cx.theme().muted_foreground;
        command = command.empty(move |_, _, _| div().p_3().text_sm().text_color(muted).child(empty));
        v_flex()
            .gap_2()
            // A dialog over this one lets clicks through while it goes. The second of a double click on its Cancel
            // would start a conversation in what is there.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.is_clicked |= event.click_count == 1;
                if !this.is_clicked {
                    cx.stop_propagation();
                }
            }))
            .child(command)
            .children(self.error.clone().map(|error| error_text(error, cx).px_2().text_sm()))
    }
}
