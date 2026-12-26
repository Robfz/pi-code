//! The parts of a changed file's line: its status, its path and how much changed.

use gpui_kit::component::h_flex;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::paths::split_path;
use pi_code_client::protocol::{FileDiff, FileStatus};
use pi_code_client::turns::FileCounts;

use crate::views::look::{Look, MICRO, MICRO_LINE};
use crate::visible::visible;

/// The letter of a status in a tinted circle.
pub fn status_badge(status: FileStatus, look: &Look) -> Div {
    let (letter, color) = match status {
        FileStatus::Added => ("A", Some(look.added)),
        FileStatus::Untracked => ("U", Some(look.added)),
        FileStatus::Modified => ("M", None),
        FileStatus::Deleted => ("D", Some(look.removed)),
        FileStatus::Renamed => ("R", None),
    };
    look.mono(h_flex())
        .flex_none()
        .size(px(16.))
        .justify_center()
        .rounded_full()
        .bg(color.map_or(look.chip, |color| color.opacity(0.12)))
        .text_size(px(10.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color.unwrap_or(look.muted))
        .child(letter)
}

fn status_name(status: FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "Added",
        FileStatus::Untracked => "Untracked",
        FileStatus::Modified => "Modified",
        FileStatus::Deleted => "Deleted",
        FileStatus::Renamed => "Renamed",
    }
}

/// "old → new" of a file that was renamed, else its path.
pub fn full_path(file: &FileDiff) -> SharedString {
    match file.old_path.as_ref().filter(|old| **old != file.path) {
        Some(old) => visible(format!("{old} → {}", file.path)),
        None => visible(file.path.clone()),
    }
}

/// What a screen reader says of the file: "Modified src/app.ts".
pub fn file_label(file: &FileDiff) -> SharedString {
    format!("{} {}", status_name(file.status), full_path(file)).into()
}

/// The path of a file, in one line: the directory gives way before the name. Its tooltip has it whole. `id`
/// is unique in the view.
pub fn file_path(id: ElementId, file: &FileDiff, look: &Look) -> impl IntoElement + use<> {
    let muted = |text: String| div().min_w_0().truncate().text_color(look.muted).child(visible(text));
    let (name, dir) = split_path(&file.path);
    let old = file.old_path.clone().filter(|old| *old != file.path);
    let whole = full_path(file);
    look.mono(div())
        .id(id)
        .flex()
        .flex_1()
        .min_w_0()
        .text_size(MICRO)
        .line_height(MICRO_LINE)
        .whitespace_nowrap()
        .when_some(old, |path, old| {
            path.child(muted(old)).child(div().flex_none().px_1().text_color(look.faint).child("→"))
        })
        .when(!dir.is_empty(), |path| path.child(muted(format!("{}/", dir.trim_end_matches('/')))))
        .child(div().flex_none().max_w_full().truncate().child(visible(name.to_owned())))
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
}

/// `+n −m`, both also when they are zero.
pub fn line_counts(counts: FileCounts, look: &Look) -> Div {
    look.mono(h_flex())
        .flex_none()
        .gap_1p5()
        .text_size(MICRO)
        .child(div().text_color(look.added).child(format!("+{}", counts.additions)))
        .child(div().text_color(look.removed).child(format!("−{}", counts.deletions)))
}

/// How much of the file changed, or why nothing of it shows.
pub fn file_counts(file: &FileDiff, counts: Option<FileCounts>, look: &Look) -> Option<Div> {
    let note = |text: &'static str| div().flex_none().text_size(MICRO).text_color(look.muted).child(text);
    match counts {
        _ if file.binary => Some(note("binary")),
        _ if file.too_large => Some(note("too large")),
        counts => counts.map(|counts| line_counts(counts, look)),
    }
}

/// "5 files +17 −2", at the end of its line.
pub fn totals(files: usize, counts: FileCounts, look: &Look) -> impl IntoElement + use<> {
    let files = crate::tools::plural(files, "file", "files");
    h_flex()
        .id("totals")
        .test_support()
        .role(Role::Label)
        .aria_label(format!("{files} +{} −{}", counts.additions, counts.deletions))
        .flex_none()
        .ml_auto()
        .gap_2()
        .child(look.mono(div()).text_size(MICRO).text_color(look.muted).child(files))
        .child(line_counts(counts, look))
}
