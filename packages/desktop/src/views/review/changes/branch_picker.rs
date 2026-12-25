//! The base that a branch is compared with, and the popover with the others: a repository can have hundreds
//! of them, so they are searched.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{Disableable as _, Icon, IndexPath, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Changes;
use crate::views::look::{Look, MICRO};
use crate::visible::visible;

/// The branches to pick from. A base that was picked and isn't one of them, as it was deleted or isn't
/// fetched yet, comes first.
fn options(branches: &[String], base: Option<&String>) -> Vec<String> {
    let missing = base.filter(|base| !branches.contains(base));
    missing.into_iter().chain(branches).cloned().collect()
}

impl Changes {
    fn toggle_picker(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = open.then(|| cx.new(|cx| CommandState::new(window, cx)));
        if let Some(command) = &self.picker {
            command.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn pick_base(&mut self, base: String, cx: &mut Context<Self>) {
        self.picker = None;
        cx.notify();
        if self.base(cx).as_ref() != Some(&base) {
            self.set_mode(|mode| mode.base = Some(base), cx);
        }
    }

    pub(super) fn render_picker(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let look = Look::of(cx);
        let base = self.base(cx);
        let name = base.clone().map_or("Pick a branch".into(), visible);
        let icon = |name| Icon::new(name).xsmall().text_color(look.muted);
        let trigger = Button::new("base-branch")
            .outline()
            .small()
            .max_w(px(224.))
            .min_w_0()
            .disabled(self.branches.is_none())
            .accessibility_label(format!("Base branch: {name}"))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_1p5()
                    .text_size(MICRO)
                    .child(icon(IconName::GitBranch))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(base.is_none(), |name| name.text_color(look.muted))
                            .child(name),
                    )
                    .child(icon(IconName::ChevronsUpDown)),
            );
        let branches = self.branches.as_ref().map(|branches| branches.branches.as_slice());
        let options: Rc<[String]> = options(branches.unwrap_or_default(), base.as_ref()).into();
        let this = cx.entity();
        Popover::new("base-branches")
            .trigger_style(StyleRefinement::default().min_w_0())
            .trigger(trigger)
            .open(self.picker.is_some())
            .on_open_change({
                let this = this.clone();
                move |open, window, cx| this.update(cx, |this, cx| this.toggle_picker(*open, window, cx))
            })
            .when_some(self.picker.clone(), |popover, command| {
                popover
                    .track_focus(&command.focus_handle(cx))
                    .content(move |_, _, _| list(&command, &options, base.as_ref(), &this))
            })
            .w(px(256.))
            .p_0()
            .overflow_hidden()
    }
}

fn list(
    command: &Entity<CommandState>,
    options: &Rc<[String]>,
    base: Option<&String>,
    changes: &Entity<Changes>,
) -> Command {
    let item =
        |branch: &String| CommandItem::new().label(visible(branch.clone())).checked(base == Some(branch));
    let (changes, picked) = (changes.clone(), options.clone());
    Command::new(command)
        .bordered(false)
        .max_h(px(300.))
        .placeholder("Search branches")
        .aria_label("Search branches")
        .items(options.iter().map(item))
        .empty(|_, _, cx| {
            let muted = Look::of(cx).muted;
            div().p_3().text_size(MICRO).text_color(muted).child("No matching branches")
        })
        .on_confirm(move |IndexPath { row, .. }, _, cx| {
            let Some(base) = picked.get(row).cloned() else { return };
            changes.update(cx, |changes, cx| changes.pick_base(base, cx));
        })
}

#[cfg(test)]
mod tests {
    use super::options;

    #[test]
    fn a_base_that_is_gone_can_still_be_picked() {
        let branches = ["dev", "main"].map(String::from);
        assert_eq!(options(&branches, None), branches);
        assert_eq!(options(&branches, Some(&"main".into())), branches);
        assert_eq!(options(&branches, Some(&"gone".into())), ["gone", "dev", "main"]);
    }
}
