//! The files a finished turn changed. Any of them opens the changes in the review pane, as they are by then.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::paths::split_path;
use pi_code_client::turns::{TurnFile, TurnStats};

use super::RowContext;
use crate::tools::{file_edits::diff_counts, plural};
use crate::views::look::{ICON, LEAD_GAP, Look, MICRO, ROW, STEP};
use crate::views::step_line::hoverable;
use crate::visible::visible;

/// Files listed; the rest are counted.
const MAX_FILES: usize = 5;

/// A line of the card, on the columns of a step line.
fn line() -> Div {
    h_flex().h(ROW).px_2().gap(LEAD_GAP).min_w_0().text_size(STEP)
}

pub fn render(row: &RowContext, stats: &TurnStats, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    // A line that opens the changes, called `name` by a screen reader.
    let opens = |line: Stateful<Div>, name: SharedString| {
        let store = row.store.clone();
        line.test_support()
            .role(Role::Button)
            .aria_label(name)
            .on_click(move |_, _, cx| store.update(cx, |store, cx| store.open_changes(cx)))
    };
    let dir = |file: &TurnFile| visible(split_path(&file.path).1.to_owned());
    // The folder they share is said once.
    let shared =
        stats.files.first().map(dir).filter(|shared| stats.files.iter().all(|file| dir(file) == *shared));
    let row_of = |id: &str, name| opens(hoverable(line().id(row.body.id(id)), cx).rounded(px(8.)), name);
    let faint = |dir: SharedString| {
        div()
            .min_w_0()
            .truncate()
            .text_size(MICRO)
            .font_weight(FontWeight::NORMAL)
            .text_color(look.faint)
            .child(dir)
    };
    let header = line()
        .font_weight(FontWeight::SEMIBOLD)
        .child(Icon::new(IconName::GitCompare).size(ICON).text_color(look.muted))
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().flex_none().child("Changed files"))
                .children(shared.clone().map(faint)),
        )
        .child(diff_counts(stats.counts(), cx));
    let files = stats.files.iter().take(MAX_FILES).enumerate().map(|(ix, file)| {
        let letter =
            look.mono(div()).text_size(MICRO).font_weight(FontWeight::SEMIBOLD).text_color(look.muted);
        let name = look.mono(div()).flex_none().child(visible(split_path(&file.path).0.to_owned()));
        let own_dir = shared.is_none().then(|| faint(dir(file)));
        let (written, status) = if file.written { ("W", "Written") } else { ("M", "Modified") };
        let label = visible(format!("{status} {}", file.path));
        row_of(&format!("file-{ix}"), label)
            .child(h_flex().flex_none().w(ICON).justify_center().child(letter.child(written)))
            .child(h_flex().flex_1().min_w_0().gap_2().child(name).children(own_dir))
            .child(diff_counts(file.counts, cx))
    });
    let more = stats.files.len().saturating_sub(MAX_FILES);
    v_flex()
        .w_full()
        .p_2()
        .rounded(px(16.))
        .bg(look.fill)
        .child(header)
        .children(files)
        .when(more > 0, |card| {
            let more = SharedString::from(plural(more, "more file", "more files"));
            let line = row_of("more-files", more.clone()).text_color(look.muted);
            card.child(line.child(div().flex_none().w(ICON)).child(more))
        })
        .child(
            opens(line().id(row.body.id("review-changes")), "Review changes".into())
                .mt_2()
                .justify_center()
                .rounded(px(8.))
                .bg(look.hover)
                .cursor_pointer()
                .hover(|button| button.bg(look.chip))
                .font_weight(FontWeight::MEDIUM)
                .text_color(look.accent_text)
                .child("Review changes")
                .child(Icon::new(IconName::ChevronRight).size(ICON)),
        )
        .into_any_element()
}
