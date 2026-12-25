//! The model and thinking level of the open conversation, and the popover that changes them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _, Toggle, ToggleGroup};
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IndexPath, Sizable as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::protocol::{Model, SessionState};

use super::text_tone;
use crate::session_actions::SessionActions;
use crate::store::Store;

fn model_name(model: &Model) -> SharedString {
    model.name.as_ref().filter(|name| !name.is_empty()).unwrap_or(&model.id).clone().into()
}

fn thinking_label(level: &str) -> String {
    match level {
        "off" => "No thinking".into(),
        "xhigh" => "XHigh".into(),
        _ => level[..1].to_uppercase() + &level[1..],
    }
}

fn is_same(a: &Model, b: &Model) -> bool {
    a.provider == b.provider && a.id == b.id
}

/// A provider's name and models.
type Provider = (String, Vec<Model>);

/// Providers in the order they first appear.
fn group_by_provider(models: Vec<Model>) -> Vec<Provider> {
    let mut groups: Vec<Provider> = Vec::new();
    for model in models {
        match groups.iter_mut().find(|(provider, _)| *provider == model.provider) {
            Some((_, group)) => group.push(model),
            None => groups.push((model.provider.clone(), vec![model])),
        }
    }
    groups
}

pub struct ModelPicker {
    store: Entity<Store>,
    /// While the popover is open.
    menu: Option<Entity<ModelMenu>>,
}

impl ModelPicker {
    pub fn new(store: Entity<Store>, cx: &mut Context<Self>) -> Self {
        cx.observe(&store, |this, store, cx| {
            let gone = |menu: &Entity<ModelMenu>| !store.read(cx).is_open(&menu.read(cx).actions.agent_id);
            if this.menu.as_ref().is_some_and(gone) {
                this.menu = None;
            }
            cx.notify();
        })
        .detach();
        Self { store, menu: None }
    }

    /// Opens the popover, which takes the focus as it is rendered, unless pi takes no commands.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let session = self.store.read(cx).session().filter(|session| session.is_ready());
        self.menu = session.map(|session| session.agent.id.clone()).map(|agent_id| {
            let actions = SessionActions { store: self.store.clone(), agent_id };
            let menu = cx.new(|cx| ModelMenu::new(actions, window, cx));
            cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
                this.menu = None;
                cx.notify();
            })
            .detach();
            menu
        });
        cx.notify();
    }

    /// Follows the popover, opened or closed by the user.
    fn toggled(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !open {
            self.menu = None;
            return cx.notify();
        }
        self.open(window, cx);
        if let Some(menu) = &self.menu {
            menu.focus_handle(cx).focus(window, cx);
        }
    }
}

impl Render for ModelPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.store.read(cx).session() else { return div().into_any_element() };
        let state = session.state.as_ref();
        let model = state.and_then(|s| s.model.as_ref());
        let name = model.map_or("Select model".into(), model_name);
        let level = model.filter(|m| m.reasoning).and(state.and_then(|s| s.thinking_level.as_deref()));
        let level = level.map(thinking_label);
        let muted = cx.theme().muted_foreground;
        let trigger = Button::new("model-picker")
            .secondary()
            .h_8()
            .px_3()
            .rounded(px(16.))
            .disabled(!session.is_ready())
            .min_w_0()
            .accessibility_label(match &level {
                Some(level) => format!("{name} · {level}"),
                None => name.to_string(),
            })
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .text_xs()
                    .child(Icon::new(IconName::Sparkles).xsmall().text_color(muted))
                    .child(div().min_w_0().truncate().child(name))
                    .children(level.map(|level| h_flex().flex_none().gap_1p5().child("·").child(level)))
                    .child(Icon::new(IconName::ChevronDown).xsmall().text_color(muted)),
            );
        if !session.is_ready() {
            return trigger.into_any_element();
        }
        let this = cx.entity();
        Popover::new("model-popover")
            .anchor(Anchor::BottomRight)
            .trigger_style(StyleRefinement::default().min_w_0())
            .trigger(trigger)
            .open(self.menu.is_some())
            .on_open_change(move |open, window, cx| {
                this.update(cx, |this, cx| this.toggled(*open, window, cx));
            })
            .when_some(self.menu.clone(), |popover, menu| {
                popover.track_focus(&menu.focus_handle(cx)).content(move |_, _, _| menu.clone())
            })
            .w(px(320.))
            .p_0()
            .overflow_hidden()
            .into_any_element()
    }
}

/// Models by provider with a search field, over the thinking levels of the current model.
struct ModelMenu {
    actions: SessionActions,
    command: Entity<CommandState>,
    /// None while they load.
    models: Option<Result<Vec<Provider>, SharedString>>,
    /// The current model is still to be highlighted in the list.
    highlight: bool,
    /// Of `levels_model`.
    levels: Result<Vec<String>, SharedString>,
    levels_model: Option<Model>,
    /// A level was chosen and isn't applied yet.
    busy: bool,
}

impl EventEmitter<DismissEvent> for ModelMenu {}

impl Focusable for ModelMenu {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.command.focus_handle(cx)
    }
}

impl ModelMenu {
    fn new(actions: SessionActions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let models = actions.api(cx).available_models(&actions.agent_id);
        cx.spawn(async move |this, cx| {
            let models = models.await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                this.models = Some(models.map(group_by_provider).map_err(|error| error.to_string().into()));
                cx.notify();
            });
        })
        .detach();
        cx.observe(&actions.store, |this, _, cx| this.load_levels(cx)).detach();
        let mut this = Self {
            actions,
            command: cx.new(|cx| CommandState::new(window, cx)),
            models: None,
            highlight: true,
            levels: Ok(Vec::new()),
            levels_model: None,
            busy: false,
        };
        this.load_levels(cx);
        this
    }

    fn state<'a>(&self, cx: &'a App) -> Option<&'a SessionState> {
        self.actions.store.read(cx).session()?.state.as_ref()
    }

    fn current<'a>(&self, cx: &'a App) -> Option<&'a Model> {
        self.state(cx)?.model.as_ref()
    }

    /// Fetches the levels of the current model, unless `levels` are its.
    fn load_levels(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(model) = self.current(cx).cloned() else { return };
        if self.levels_model.as_ref().is_some_and(|m| is_same(m, &model)) {
            return;
        }
        self.levels_model = Some(model.clone());
        let levels = self.actions.api(cx).available_thinking_levels(&self.actions.agent_id);
        cx.spawn(async move |this, cx| {
            let levels = levels.await;
            let _ = this.update(cx, |this, cx| {
                if this.levels_model.as_ref().is_some_and(|m| is_same(m, &model)) {
                    this.levels = levels.map_err(|error| error.to_string().into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn choose(&mut self, index: IndexPath, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ok(groups)) = &self.models else { return };
        let model = &groups[index.section].1[index.row];
        if !self.current(cx).is_some_and(|current| is_same(current, model)) {
            self.actions.set_model(&model.provider, &model.id, window, cx).detach();
        }
        cx.emit(DismissEvent);
    }

    fn choose_level(&mut self, level: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let action = self.actions.set_thinking_level(level, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            action.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// Highlights the current model once the list has the models, which it gets as it renders.
    fn highlight_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (true, Some(Ok(groups))) = (self.highlight, &self.models) else { return };
        let current = self.current(cx);
        let index = groups.iter().enumerate().find_map(|(section, (_, models))| {
            let row = models.iter().position(|m| current.is_some_and(|current| is_same(m, current)))?;
            Some(IndexPath::new(row).section(section))
        });
        self.highlight = false;
        if index.is_some() {
            let command = self.command.clone();
            window.defer(cx, move |window, cx| {
                command.update(cx, |command, cx| command.set_selected_index(index, window, cx));
            });
        }
    }

    fn render_models(&self, cx: &mut Context<Self>) -> Command {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, text_tone(theme.danger, cx));
        let note = match &self.models {
            None => None,
            Some(Ok(_)) => Some(("No models.".into(), muted)),
            Some(Err(error)) => Some((error.clone(), danger)),
        };
        let current = self.current(cx);
        let groups = self.models.iter().flatten().flatten().map(|(provider, models)| {
            let item = |model: &Model| {
                CommandItem::new()
                    .label(model_name(model))
                    .keywords([format!("{}/{}", model.provider, model.id)])
                    .checked(current.is_some_and(|current| is_same(current, model)))
            };
            CommandGroup::new().label(provider.clone()).items(models.iter().map(item))
        });
        let command =
            Command::new(&self.command).bordered(false).max_h(px(340.)).placeholder("Search models").empty(
                move |_, _, _| {
                    let line = h_flex().w_full().p_3().gap_2().text_xs();
                    match note.clone() {
                        Some((text, color)) => line
                            .text_color(color)
                            .child(div().flex_1().min_w_0().whitespace_normal().child(text)),
                        None => line.text_color(muted).child(Spinner::new().xsmall()).child("Loading…"),
                    }
                },
            );
        let this = cx.entity();
        groups.fold(command, Command::group).on_confirm(move |index, window, cx| {
            this.update(cx, |this, cx| this.choose(index, window, cx));
        })
    }

    fn render_levels(&self, model: &Model, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let level = self.state(cx).and_then(|s| s.thinking_level.clone());
        let title = h_flex()
            .justify_between()
            .gap_3()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child("Thinking")
            .child(div().min_w_0().truncate().child(model_name(model)));
        let choice = match &self.levels {
            Err(error) => div()
                .text_xs()
                .text_color(text_tone(theme.danger, cx))
                .child(error.clone())
                .into_any_element(),
            Ok(levels) => {
                let toggle = |name: &String| {
                    let checked = level.as_ref() == Some(name);
                    Toggle::new(SharedString::from(name.clone()))
                        .label(name.clone())
                        .checked(checked)
                        .flex_1()
                        .min_w_0()
                        .px_0()
                        .text_xs()
                        .when(checked, |toggle| toggle.bg(theme.tab_active).shadow_xs())
                };
                let names = levels.clone();
                ToggleGroup::new("thinking-levels")
                    .single()
                    .small()
                    .disabled(self.busy)
                    .accessibility_label("Thinking level")
                    .w_full()
                    .min_h(px(28.))
                    .gap_0p5()
                    .p_0p5()
                    .rounded_md()
                    .bg(theme.tab_bar_segmented)
                    .children(levels.iter().map(toggle))
                    // None is checked after a click on the current level.
                    .on_click(cx.listener(move |this, checked: &Vec<bool>, window, cx| {
                        if let Some(ix) = checked.iter().position(|checked| *checked) {
                            this.choose_level(&names[ix], window, cx);
                        }
                    }))
                    .into_any_element()
            }
        };
        v_flex().gap_2().p_3().border_t_1().border_color(theme.border).child(title).child(choice)
    }
}

impl Render for ModelMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.highlight_current(window, cx);
        let reasoning = self.current(cx).filter(|model| model.reasoning).cloned();
        v_flex().child(self.render_models(cx)).children(reasoning.map(|model| self.render_levels(&model, cx)))
    }
}
