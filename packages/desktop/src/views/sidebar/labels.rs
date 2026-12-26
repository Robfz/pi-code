//! What is over the conversations in the sidebar: the headings, and the labels of groups and checkouts with what
//! is done in them.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Disableable as _, Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::overview::{CheckoutItem, FolderKind, GroupItem, GroupKind, Section, Status};

use super::rows::{GAP, LABEL, UNDER};
use super::{Ask, Colors, is_focus_shown, opener};
use crate::store::Store;
use crate::views::conversation_row::status_mark;
use crate::views::look::{META, MICRO_LINE, SMALL_ICON};
use crate::visible::visible;

/// The hover group of a label.
const HOVER: &str = "label";

/// Lucide's pin, filled.
const PINNED: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"
    stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 17v5"/>
    <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>
    </svg>"#;

pub fn heading(section: Section, cx: &App) -> AnyElement {
    let color = Colors::of(cx).look.muted;
    let text =
        h_flex().h(LABEL).pl(px(36.)).text_size(META).font_weight(FontWeight::SEMIBOLD).text_color(color);
    div()
        .id(section.title())
        .role(Role::Heading)
        .aria_label(section.title())
        .test_support()
        .pt(GAP)
        .pb(UNDER)
        .child(text.child(section.title()))
        .into_any_element()
}

/// The icon, the name and the state of a label's place.
fn texts(
    icon: AnyElement,
    name: &str,
    path: &str,
    branch: Option<&str>,
    missing: bool,
    faint: Hsla,
) -> [Option<AnyElement>; 4] {
    let path = visible(path.to_owned());
    let name = div()
        .id("name")
        .min_w_0()
        .truncate()
        .tooltip(move |window, cx| Tooltip::new(path.clone()).max_w(px(480.)).build(window, cx))
        .child(visible(name.to_owned()));
    let extra = || h_flex().font_weight(FontWeight::NORMAL).text_color(faint);
    let branch = branch.map(|branch| {
        let icon = Icon::new(IconName::GitBranch).size(px(12.));
        let mut branch = extra()
            .id("branch")
            .min_w_0()
            .gap_1()
            .overflow_hidden()
            .tooltip(|window, cx| Tooltip::new("Branch").build(window, cx))
            .child(icon)
            .child(div().min_w_0().truncate().child(visible(branch.to_owned())));
        // It gives way before the name does.
        branch.style().flex_shrink = Some(1000.);
        branch.into_any_element()
    });
    let missing = missing.then(|| {
        let missing = extra().id("missing").flex_none().italic().child("missing");
        missing.tooltip(|window, cx| Tooltip::new("The folder is gone").build(window, cx)).into_any_element()
    });
    let icon = h_flex().w_4().flex_none().justify_center().child(icon);
    [Some(icon.into_any_element()), Some(name.into_any_element()), branch, missing]
}

fn icon(icon: IconName, cx: &App) -> AnyElement {
    Icon::new(icon).size(SMALL_ICON).text_color(Colors::of(cx).look.muted).into_any_element()
}

fn action(id: &'static str, icon: impl Into<Icon>, name: String, cx: &App) -> Button {
    let button = Button::new(id).ghost().small().icon(Icon::new(icon).xsmall());
    button.text_color(Colors::of(cx).look.muted).accessibility_label(name)
}

/// Starts a conversation in the folder. While one starts there, `is_starting`, it says so.
fn start(cwd: &str, label: &str, is_starting: bool, store: &Entity<Store>, cx: &App) -> Button {
    let icon = if is_starting { IconName::LoaderCircle } else { IconName::Plus };
    let button = action("start", icon, format!("New conversation in {}", visible(label.to_owned())), cx);
    let is_off = store.read(cx).opening().is_some() || store.read(cx).is_being_removed(cwd);
    let (store, cwd) = (store.clone(), cwd.to_owned());
    button
        .tooltip("New conversation")
        .disabled(is_off)
        .on_click(move |_, _, cx| store.update(cx, |store, cx| store.start_in(&cwd, cx)))
}

/// Whether what is being opened is a new conversation in this folder.
fn is_starting(cwd: &str, store: &Entity<Store>, cx: &App) -> bool {
    store.read(cx).opening().is_some_and(|opening| opening.key.is_none() && opening.cwd == cwd)
}

/// Shows a button of a label only while the pointer or the focus is in the label, unless it is `kept`.
fn revealed(id: &'static str, kept: bool, button: Button) -> AnyElement {
    div()
        .id(id)
        .when(!kept, |el| el.opacity(0.).group_hover(HOVER, |el| el.opacity(1.)))
        .child(button)
        .into_any_element()
}

/// The label of a folder or a repository. A click on it collapses the group or opens it.
pub fn group(
    id: SharedString,
    group: &GroupItem,
    focus: &FocusHandle,
    store: &Entity<Store>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = Colors::of(cx);
    let is_focused = is_focus_shown(focus, window, cx);
    let kind = match group.kind {
        GroupKind::Folder => IconName::Folder,
        GroupKind::Repository => IconName::FolderGit2,
    };
    let texts = texts(
        icon(kind, cx),
        &group.label,
        &group.path,
        group.branch.as_deref(),
        group.missing,
        colors.look.faint,
    );
    let marks = group.marks.iter().map(|status| status_mark(*status, cx));
    let label = visible(group.label.clone());
    let mut name = vec![label.as_ref()];
    name.extend(group.missing.then_some("missing"));
    name.extend(group.marks.iter().map(|status| -> &str { status.label() }));
    let name = name.join(", ");
    let title = match group.can_collapse {
        true => {
            let chevron = if group.collapsed { IconName::ChevronRight } else { IconName::ChevronDown };
            let is_shown = group.collapsed || is_focused;
            let chevron = div()
                .id("chevron")
                .flex_none()
                .when(!is_shown, |el| el.opacity(0.).group_hover(HOVER, |el| el.opacity(1.)))
                .child(Icon::new(chevron).size(px(12.)).text_color(colors.look.faint));
            let (store, path, collapsed) = (store.clone(), group.path.clone(), group.collapsed);
            opener("toggle", name, cx)
                .aria_expanded(!collapsed)
                .on_click(move |_, _, cx| {
                    store.update(cx, |store, cx| store.set_collapsed(&path, !collapsed, cx));
                })
                .map(|button| line(button, texts))
                .children(marks)
                .child(chevron)
                .into_any_element()
        }
        false => {
            let label = div().id("label").role(Role::Label).aria_label(name).test_support();
            line(label.flex(), texts).into_any_element()
        }
    };

    let is_repository = group.kind == GroupKind::Repository;
    let pin = is_repository.then(|| {
        let icon = if group.pinned { Icon::default().data(PINNED) } else { Icon::new(IconName::Pin) };
        let (store, path, pinned) = (store.clone(), group.path.clone(), group.pinned);
        let pin = action("pin", icon, format!("Pin {label}"), cx)
            .toggled(pinned)
            .tooltip(if pinned { "Unpin" } else { "Pin" })
            .on_click(move |_, _, cx| store.update(cx, |store, cx| store.set_pinned(&path, !pinned, cx)));
        revealed("pin-action", pinned || is_focused, pin)
    });
    let new_worktree = is_repository.then(|| {
        let (store, ask) = (store.clone(), Ask::NewWorktree(group.path.clone(), label.clone()));
        let new = action("new-worktree", IconName::GitBranchPlus, format!("New worktree in {label}"), cx)
            .tooltip("New worktree")
            .on_click(move |_, window, cx| ask.clone().open(&store, window, cx));
        revealed("new-worktree-action", is_focused, new)
    });
    let start = group.start_in.as_ref().map(|place| {
        let is_starting = is_starting(&place.cwd, store, cx);
        let start = start(&place.cwd, &place.label, is_starting, store, cx);
        revealed("start-action", is_starting || is_focused, start)
    });
    div()
        .pt(GAP)
        .child(
            h_flex()
                .id(id)
                .group(HOVER)
                .track_focus(focus)
                .h(LABEL)
                .rounded(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(colors.look.muted)
                .when(group.is_current, |label| label.bg(colors.current).text_color(colors.look.foreground))
                .child(title)
                .child(h_flex().flex_none().pr_1().children(pin).children(new_worktree).children(start)),
        )
        .into_any_element()
}

/// A checkout's label. A click on it opens the latest conversation there.
pub fn checkout(
    id: SharedString,
    checkout: &CheckoutItem,
    focus: &FocusHandle,
    store: &Entity<Store>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = Colors::of(cx);
    let is_focused = is_focus_shown(focus, window, cx);
    let removing = store.read(cx).removing();
    let is_removing = removing == Some(&*checkout.cwd);
    let lead = match checkout.is_opening || is_removing {
        true => status_mark(Status::Working, cx).into_any_element(),
        false => icon(IconName::GitFork, cx),
    };
    let texts = texts(
        lead,
        &checkout.name,
        &checkout.cwd,
        checkout.branch.as_deref(),
        checkout.missing,
        colors.look.faint,
    );
    let label = visible(checkout.label.clone());
    let name = if checkout.missing { format!("{label}, missing") } else { label.to_string() };
    let open = opener("open", name, cx)
        .disabled(store.read(cx).is_latest_leaving(&checkout.cwd))
        .styles(|styles| styles.disabled(|style| style.opacity(0.6)))
        .on_click({
            let (store, cwd) = (store.clone(), checkout.cwd.clone());
            move |_, _, cx| store.update(cx, |store, cx| store.open_folder(&cwd, cx))
        });
    let start = checkout.can_start_in.then(|| {
        let is_starting = is_starting(&checkout.cwd, store, cx);
        let start = start(&checkout.cwd, &checkout.label, is_starting, store, cx);
        revealed("start-action", is_starting || is_focused, start)
    });
    let remove = (checkout.kind == FolderKind::Worktree).then(|| {
        let icon = if is_removing { IconName::LoaderCircle } else { IconName::X };
        let ask = Ask::RemoveWorktree(checkout.cwd.clone(), visible(checkout.name.clone()));
        let store = store.clone();
        let remove = action("remove", icon, format!("Remove worktree {label}"), cx)
            .tooltip("Remove worktree")
            .disabled(removing.is_some())
            .on_click(move |_, window, cx| ask.clone().open(&store, window, cx));
        revealed("remove-action", is_removing || is_focused, remove)
    });
    div()
        .pl(px(12.))
        .child(
            h_flex()
                .id(id)
                .group(HOVER)
                .track_focus(focus)
                .h(LABEL)
                .rounded(px(12.))
                .text_color(colors.look.subtle)
                .hover(|label| label.bg(colors.look.chip))
                .child(line(open, texts))
                .child(h_flex().flex_none().pr_1().children(start).children(remove)),
        )
        .into_any_element()
}

/// Lays out the texts of a label.
fn line<E: Styled + ParentElement>(label: E, texts: [Option<AnyElement>; 4]) -> E {
    let label = label.flex_1().min_w_0().h_full().items_center().gap_3().px(px(7.));
    label.text_size(META).line_height(MICRO_LINE).children(texts.into_iter().flatten())
}
