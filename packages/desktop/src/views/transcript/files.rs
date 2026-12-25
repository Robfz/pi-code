//! The files a finished turn changed.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::paths::split_path;
use pi_code_client::turns::{TurnFile, TurnStats};

use crate::tools::{file_edits::diff_counts, plural};
use crate::views::look::{ICON, LEAD_GAP, Look, MICRO, ROW, STEP};
use crate::visible::visible;

/// Files listed; the rest are counted.
const MAX_FILES: usize = 5;

/// A line of the card, on the columns of a step line.
fn line() -> Div {
    h_flex().h(ROW).px_2().gap(LEAD_GAP).min_w_0().text_size(STEP)
}

pub fn render(stats: &TurnStats, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let dir = |file: &TurnFile| visible(split_path(&file.path).1.to_owned());
    // The folder they share is said once.
    let shared =
        stats.files.first().map(dir).filter(|shared| stats.files.iter().all(|file| dir(file) == *shared));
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
    let files = stats.files.iter().take(MAX_FILES).map(|file| {
        let letter =
            look.mono(div()).text_size(MICRO).font_weight(FontWeight::SEMIBOLD).text_color(look.muted);
        let name = look.mono(div()).flex_none().child(visible(split_path(&file.path).0.to_owned()));
        let own_dir = shared.is_none().then(|| faint(dir(file)));
        line()
            .child(h_flex().flex_none().w(ICON).justify_center().child(letter.child(if file.written {
                "W"
            } else {
                "M"
            })))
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
            let more = plural(more, "more file", "more files");
            card.child(line().text_color(look.muted).child(div().flex_none().w(ICON)).child(more))
        })
        .into_any_element()
}
