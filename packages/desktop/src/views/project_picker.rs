//! The dialog that starts a conversation: the known projects, and any folder by its path.

use std::cell::Cell;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::dialog::DialogId;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, IndexPath, Sizable as _, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::api::{Api, ApiError};
use pi_code_client::protocol::{AgentInfo, DirSuggestion, ProjectSummary};

use super::clock::now_ms;
use super::error_text;
use crate::format::relative_time;
use crate::overview::{Recency, base_name, checkout_name};
use crate::store::Store;

const COMPLETION_DEBOUNCE: Duration = Duration::from_millis(250);

pub struct ProjectPicker {
    store: Entity<Store>,
    command: Entity<CommandState>,
    dialog: Option<DialogId>,
    /// None while loading. Most recently prompted first.
    projects: Option<Vec<ProjectSummary>>,
    /// Folders completing the typed path, or the previous one until the server answers.
    folders: Vec<DirSuggestion>,
    error: Option<SharedString>,
    /// A conversation is starting; nothing else can be picked.
    starting: bool,
    completion: Task<()>,
}

/// What a row does when picked.
#[derive(Clone)]
enum Choice {
    /// Starts a conversation in the folder.
    Start(String),
    /// Completes the path with the folder.
    Complete(DirSuggestion),
    Project(ProjectSummary),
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

    fn open(store: Entity<Store>, window: &mut Window, cx: &mut App) {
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
                this.projects = Some(result.unwrap_or_else(|error| {
                    this.error = Some(error.to_string().into());
                    Vec::new()
                }));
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
                    this.error = Some(error.to_string().into());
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
    fn choices(&self, cx: &App) -> Vec<(Option<&'static str>, Vec<Choice>)> {
        let query = self.command.read(cx).query(cx);
        let query = query.trim();
        let matching = query.to_lowercase();
        let projects = self.projects.iter().flatten();
        let projects = projects
            .filter(|project| is_path(query) || project.cwd.to_lowercase().contains(&matching))
            .cloned()
            .map(Choice::Project)
            .collect();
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

    fn pick(&mut self, ix: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.choices(cx).get(ix.section).and_then(|(_, choices)| choices.get(ix.row)).cloned();
        match choice {
            Some(Choice::Start(path)) => self.start(path, window, cx),
            Some(Choice::Project(project)) => self.start(project.cwd, window, cx),
            Some(Choice::Complete(folder)) => {
                let path = format!("{}/", normalize(&folder.path));
                self.command.update(cx, |command, cx| command.set_query(path, window, cx));
            }
            None => {}
        }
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
        let api = store.read(cx).api.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = start_in(&api, &path).await;
            cx.update(|window, cx| {
                match result {
                    // Also when the dialog was closed meanwhile.
                    Ok((agent, warning)) => {
                        store.update(cx, |store, cx| store.select(agent.id, cx));
                        if let Some(warning) = warning {
                            window.push_notification(Notification::warning(warning), cx);
                        }
                        if let Some(id) = this.read_with(cx, |this, _| this.dialog).ok().flatten() {
                            window.close_dialog_by_id(id, cx);
                        }
                    }
                    Err(error) => {
                        let _ = this.update(cx, |this, cx| {
                            this.starting = false;
                            this.error = Some(error.into());
                            this.command.update(cx, |command, cx| command.set_loading(false, window, cx));
                            cx.notify();
                        });
                    }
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
                CommandItem::new().icon(IconName::Plus).label(format!("Start in {path}")).disabled(disabled)
            }
            Choice::Complete(folder) => {
                let label = base_name(&folder.path).to_owned();
                let path: SharedString = folder.path.into();
                let item = CommandItem::new().label(label.clone()).disabled(disabled);
                item.child(move |_, cx| {
                    let (picker, start) = (picker.clone(), path.clone());
                    row(IconName::Folder, label.clone().into(), path.clone(), cx)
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
            Choice::Project(project) => {
                let missing = project.layout.as_ref().is_some_and(|layout| layout.missing);
                let label: SharedString = match &project.layout {
                    Some(layout) if layout.role != "container" => {
                        format!("{}/{}", base_name(&layout.repo), checkout_name(layout, &project.cwd))
                    }
                    _ => base_name(&project.cwd).to_owned(),
                }
                .into();
                let recency = Recency::new(project.last_prompt_at.as_deref(), &project.created_at);
                let path: SharedString = project.cwd.into();
                let count = project.session_count;
                let item = CommandItem::new().label(label.clone()).disabled(disabled || missing);
                item.child(move |_, cx| {
                    let time = relative_time(recency.at, now_ms());
                    let state = if missing { "missing · " } else { "" };
                    row(IconName::FolderOpen, label.clone(), path.clone(), cx)
                        .child(detail(format!("{state}{count} · {time}"), cx))
                })
            }
        }
    }
}

/// An icon, and a name over its path.
fn row(icon: IconName, name: SharedString, path: SharedString, cx: &App) -> Div {
    let theme = cx.theme();
    let path = div().text_xs().text_color(theme.muted_foreground).truncate().child(path);
    h_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(Icon::new(icon).small().text_color(theme.muted_foreground))
        .child(v_flex().flex_1().min_w_0().child(div().truncate().child(name)).child(path))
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

/// Starts a conversation in the folder. The server refuses a repo's container folder: its main
/// checkout opens instead, with a warning.
async fn start_in(api: &Api, path: &str) -> Result<(AgentInfo, Option<String>), String> {
    let cwd = resolve(api, path).await?;
    let error = match api.open_agent(&cwd).await {
        Ok(agent) => return Ok((agent, None)),
        Err(error) => error,
    };
    let main = match &error {
        ApiError::Response { code, details, .. } if code == "container_folder" => details.get("main"),
        _ => None,
    };
    let Some(main) = main.and_then(|main| main.as_str()) else { return Err(error.to_string()) };
    let agent = api.open_agent(main).await.map_err(|error| error.to_string())?;
    let warning = format!("{cwd} is a repo's container folder; opening its main checkout, {main}");
    Ok((agent, Some(warning)))
}

impl Render for ProjectPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picker = cx.entity();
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
                picker.update(cx, |picker, cx| picker.pick(ix, window, cx));
            });
        for (label, choices) in self.choices(cx) {
            let group = CommandGroup::new().items(choices.into_iter().map(|choice| self.item(choice, cx)));
            command = command.group(match label {
                Some(label) => group.label(label),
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
            .child(command)
            .children(self.error.clone().map(|error| error_text(error, cx).px_2().text_sm()))
    }
}
