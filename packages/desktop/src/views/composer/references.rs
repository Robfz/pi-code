//! References in the composer's text, as units of the input: in the colour of links, deleted whole, and the
//! caret goes over them. They are found in the text after every change to it, whatever made the change, and
//! are nowhere else: the draft, what is copied and what is sent are the text alone.

use std::ops::Range;

use gpui_kit::component::input::{InlineToken, InlineTokenContext, InputContent, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pi_code_client::refs::find_refs;

use crate::views::look::Look;
use crate::visible::visible;

/// References after these stay text: the input lays all of its units out at every keystroke, and a pasted
/// log can have thousands.
const MAX_UNITS: usize = 100;
/// So do those after which their places add up to more than this, in bytes. For each unit the input reads the
/// text from its start, which takes up to 10 ms for all of this.
const MAX_READ: usize = 2 << 20;

/// Makes units of the references in the text. One that the caret or an end of a selection is in stays text
/// until they are out of it, and while an input method composes nothing changes: the input refuses both.
pub fn mark(input: &mut TextareaState, cx: &mut Context<TextareaState>) {
    if input.is_composing() {
        return;
    }
    let text = input.value();
    let selections = input.selections();
    let is_cut = |range: &Range<usize>| {
        let ends = selections.iter().flat_map(|(selection, _)| [selection.start, selection.end]);
        ends.into_iter().any(|at| range.start < at && at < range.end)
    };
    let mut read = 0;
    let is_near = |range: &Range<usize>| {
        read += range.end;
        read <= MAX_READ
    };
    let refs = find_refs(&text).into_iter().map(|(range, _)| range);
    let refs = refs.filter(|range| !is_cut(range)).take(MAX_UNITS).take_while(is_near);
    let refs: Vec<_> = refs.filter(|range| can_be_unit(&text, range)).collect();
    if input.tokens().iter().map(|unit| unit.range()).eq(refs.iter().cloned()) {
        return;
    }
    let content = refs.into_iter().try_fold(InputContent::new(text.clone()), |content, range| {
        let unit = unit(&text[range.clone()]);
        content.with_token(range, unit)
    });
    // It takes all that is left.
    if let Ok(content) = content {
        let _ = input.set_tokens(content, cx);
    }
}

fn unit(text: &str) -> InlineToken {
    let text = SharedString::from(text.to_owned());
    InlineToken::new(text.clone(), text.clone()).with_label(visible(text))
}

/// Whether the input takes the reference as a unit. It refuses one with a tab in its path, or an accent on its
/// last digit, which the characters beside it tell.
fn can_be_unit(text: &str, range: &Range<usize>) -> bool {
    let before = text[..range.start].chars().next_back().map_or(0, char::len_utf8);
    let after = text[range.end..].chars().next().map_or(0, char::len_utf8);
    let around = text[range.start - before..range.end + after].to_owned();
    InputContent::new(around).with_token(before..before + range.len(), unit(&text[range.clone()])).is_ok()
}

/// Room for the space after a reference that fills its row, which else would start the next one.
const SPACE: Pixels = px(6.);

/// A reference as the text around it, but for its colour. One that is wider than the composer loses its
/// start.
pub fn render(unit: &InlineTokenContext, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let look = Look::of(cx);
    div()
        .max_w(unit.available_width() - SPACE)
        .truncate()
        .text_ellipsis_start()
        .cursor_text()
        .text_color(look.link)
        // The input shows no selection either while the window isn't active.
        .when(unit.is_selected() && window.is_window_active(), |unit| unit.bg(look.selection))
        .child(unit.token().label().clone())
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::{InputContent, Textarea, TextareaState};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, ClipboardItem, Context, Entity, EntityInputHandler as _, IntoElement,
        ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div, px,
    };

    use super::{MAX_READ, MAX_UNITS, can_be_unit, mark, render, unit};
    use pi_code_client::refs::find_refs;

    struct Input(Entity<TextareaState>);

    impl Render for Input {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.)).child(Textarea::new(&self.0).token(render))
        }
    }

    /// An input whose references are kept up, with the focus.
    fn open(cx: &mut TestAppContext) -> (Entity<TextareaState>, &mut VisualTestContext) {
        cx.update(crate::app::init);
        let mut input = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 9));
            cx.observe(&state, |_, state, cx| state.update(cx, mark)).detach();
            state.update(cx, |state, cx| state.focus(window, cx));
            input = Some(state.clone());
            Input(state)
        });
        cx.update(|window, _| window.activate_window());
        (input.unwrap(), cx)
    }

    /// The text with its units in brackets, and `|` at the caret or at both ends of the selection.
    fn shown(input: &Entity<TextareaState>, cx: &mut VisualTestContext) -> String {
        input.read_with(cx, |input, _| {
            let (text, selection) = (input.value(), input.selected_range());
            let units: Vec<_> = input.tokens().iter().map(|unit| unit.range()).collect();
            let mut shown = String::new();
            for (at, c) in text.char_indices().map(|(at, c)| (at, Some(c))).chain([(text.len(), None)]) {
                shown.extend(units.iter().filter(|unit| unit.end == at).map(|_| ']'));
                shown.extend((selection.start == at || selection.end == at).then_some('|'));
                shown.extend(units.iter().filter(|unit| unit.start == at).map(|_| '['));
                shown.extend(c);
            }
            shown
        })
    }

    fn set(input: &Entity<TextareaState>, cx: &mut VisualTestContext, text: &str) {
        let at = text.find('|').unwrap();
        let text = text.replace('|', "");
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                input.set_value(text, window, cx);
                input.set_selected_range(at..at, cx);
            });
        });
    }

    fn press(cx: &mut VisualTestContext, keys: &str) {
        for key in keys.split(' ') {
            cx.update(|window, cx| window.press(key, cx));
        }
    }

    #[gpui::test]
    fn a_reference_is_a_unit_for_as_long_as_the_text_is_one(cx: &mut TestAppContext) {
        let (input, cx) = open(cx);
        let typed = [
            ("see ", "see |"),
            ("@a.ts:", "see @a.ts:|"),
            ("4", "see [@a.ts:4]|"),
            ("2", "see [@a.ts:42]|"),
            ("-", "see @a.ts:42-|"),
            ("57", "see [@a.ts:42-57]|"),
            ("x", "see @a.ts:42-57x|"),
            (" #1", "see @a.ts:42-57x [#1]|"),
            ("2", "see @a.ts:42-57x [#12]|"),
            (".", "see @a.ts:42-57x [#12].|"),
            ("a", "see @a.ts:42-57x [#12].a|"),
        ];
        for (text, expected) in typed {
            cx.simulate_input(text);
            assert_eq!(shown(&input, cx), expected);
        }
        // Undone and done again, whatever a step takes back.
        let mut texts = vec![input.read_with(cx, |input, _| input.value())];
        while !texts.last().unwrap().is_empty() {
            press(cx, "secondary-z");
            texts.push(input.read_with(cx, |input, _| input.value()));
            assert!(texts.len() < 50);
        }
        for text in texts.iter().rev().skip(1) {
            press(cx, "secondary-shift-z");
            assert_eq!(input.read_with(cx, |input, _| input.value()), *text);
        }
        assert_eq!(shown(&input, cx), "see @a.ts:42-57x [#12].a|");
    }

    #[gpui::test]
    fn a_unit_is_deleted_whole_and_the_caret_goes_over_it(cx: &mut TestAppContext) {
        let (input, cx) = open(cx);
        for (text, keys, expected) in [
            ("a @\"b c.ts\":4-9| d", "backspace", "a | d"),
            ("a |@b.ts:4 d", "delete", "a | d"),
            ("a @b.ts:4| d", "alt-backspace", "a | d"),
            ("a #12| d", "left", "a |[#12] d"),
            ("a |#12 d", "right", "a [#12]| d"),
            ("a #12| d", "shift-left", "a |[#12]| d"),
            ("a #12| d", "shift-left backspace", "a | d"),
            ("a #12| d", "shift-left x", "a x| d"),
            ("a #12| d", "backspace secondary-z", "a [#12]| d"),
            ("a |#12 d", "x", "a x|[#12] d"),
            ("a |@b.ts:4 d", "x", "a x|@b.ts:4 d"),
            // One that comes to be around the caret, until that leaves it.
            ("a |b.ts:4 d", "@", "a @|b.ts:4 d"),
            ("a |b.ts:4 d", "@ secondary-right", "a [@b.ts:4] d|"),
            ("a @b.ts:x|4 d", "backspace", "a @b.ts:|4 d"),
            ("a @b.ts:x|4 d", "backspace right", "a [@b.ts:4]| d"),
        ] {
            set(&input, cx, text);
            for key in keys.split(' ') {
                match key {
                    "x" | "@" => cx.simulate_input(key),
                    key => press(cx, key),
                }
            }
            assert_eq!(shown(&input, cx), expected, "{text} {keys}");
        }
        // Copied, cut and pasted as the text it is.
        set(&input, cx, "a #12| d");
        press(cx, "shift-left secondary-x end secondary-v");
        assert_eq!(shown(&input, cx), "a  d[#12]|");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("#12"));
        cx.write_to_clipboard(ClipboardItem::new_string("\n@a.ts:1 and @b.ts:2-3\n".into()));
        press(cx, "secondary-v");
        assert_eq!(shown(&input, cx), "a  d[#12]\n[@a.ts:1] and [@b.ts:2-3]\n|");
    }

    #[gpui::test]
    fn what_an_input_method_composes_is_text_until_it_is_done(cx: &mut TestAppContext) {
        let (input, cx) = open(cx);
        set(&input, cx, "#1 |");
        let compose = |cx: &mut VisualTestContext, text: &str| {
            cx.update(|window, cx| {
                input.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(None, text, None, window, cx)
                });
            });
        };
        compose(cx, "#2");
        assert_eq!(shown(&input, cx), "[#1] #2|");
        compose(cx, "#23");
        assert_eq!(shown(&input, cx), "[#1] #23|");
        cx.update(|window, cx| input.update(cx, |input, cx| input.unmark_text(window, cx)));
        assert_eq!(shown(&input, cx), "[#1] [#23]|");
        // Right after one.
        compose(cx, "é");
        assert_eq!(shown(&input, cx), "[#1] [#23]é|");
        cx.update(|window, cx| {
            input.update(cx, |input, cx| input.replace_text_in_range(None, "4", window, cx))
        });
        assert_eq!(shown(&input, cx), "[#1] [#234]|");
        press(cx, "secondary-z");
        assert_eq!(shown(&input, cx), "[#1] [#23]|");
    }

    #[gpui::test]
    fn what_cannot_be_a_unit_stays_text(cx: &mut TestAppContext) {
        let (input, cx) = open(cx);
        set(&input, cx, "@\"a\tb.ts\":3 #1\u{301} #2|");
        assert_eq!(shown(&input, cx), "@\"a\tb.ts\":3 #1\u{301} [#2]|");
        let many = "#1 ".repeat(MAX_UNITS + 50) + "|";
        set(&input, cx, &many);
        assert_eq!(input.read_with(cx, |input, _| input.tokens().len()), MAX_UNITS);
        let far = format!("#1 {}#2 #3 #4|", " ".repeat(MAX_READ / 2 - 10));
        set(&input, cx, &far);
        let units = input.read_with(cx, |input, _| {
            input.tokens().iter().map(|unit| unit.token().text().clone()).collect::<Vec<_>>()
        });
        assert_eq!(units, ["#1", "#2", "#3"], "the last one is read from too far");
        // Each caret counts.
        set(&input, cx, "@a.ts:1 #12|");
        input.update(cx, |input, cx| {
            input.set_tokens("@a.ts:1 #12".into(), cx).unwrap();
            input.add_selection(3..3, cx);
            mark(input, cx);
            assert_eq!((input.tokens().len(), input.tokens()[0].range()), (1, 8..11));
        });
        // So does each end of a selection.
        input.update(cx, |input, cx| {
            for selection in [3..11, 0..10] {
                input.set_tokens("@a.ts:1 #12".into(), cx).unwrap();
                input.set_selected_range(selection, cx);
                mark(input, cx);
                assert_eq!(input.tokens().len(), 1);
            }
        });
    }

    #[gpui::test]
    fn a_long_reference_is_within_the_width(cx: &mut TestAppContext) {
        let (input, cx) = open(cx);
        set(&input, cx, &format!("see @{}long.ts:4|", "folder/".repeat(30)));
        cx.update(|window, cx| window.render_frame(cx));
        let bounds =
            input.read_with(cx, |input, _| input.range_to_bounds(&input.tokens()[0].range()).unwrap());
        assert!(bounds.right() <= px(300.) && bounds.size.width > px(200.), "{bounds:?}");
        assert!(shown(&input, cx).ends_with("long.ts:4]|"));
    }

    /// Edits of every kind in any order.
    #[gpui::test]
    fn units_never_change_what_the_text_is(cx: &mut TestAppContext) {
        let (input, cx) = open(cx);
        let mut seed = 7_u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        const PIECES: [&str; 14] =
            ["@", "a.ts", ":", "4", "2", "-9", " ", "#", "1", "x", "\n", "é", "@b.ts:3 ", "\"c d\""];
        const KEYS: [&str; 10] = [
            "backspace",
            "delete",
            "left",
            "right",
            "shift-left",
            "shift-right",
            "up",
            "secondary-z",
            "secondary-shift-z",
            "alt-backspace",
        ];
        for round in 0..60 {
            set(&input, cx, "see @a.ts:1 and #7|");
            let mut ends = Vec::new();
            for _ in 0..40 {
                match random(2) {
                    0 => cx.simulate_input(PIECES[random(PIECES.len())]),
                    _ => press(cx, KEYS[random(KEYS.len())]),
                }
                input.read_with(cx, |input, _| {
                    let text = input.value();
                    let refs: Vec<_> = find_refs(&text).into_iter().map(|(range, _)| range).collect();
                    let selection = input.selected_range();
                    let is_cut = |unit: &std::ops::Range<usize>| {
                        [selection.start, selection.end].iter().any(|at| unit.start < *at && *at < unit.end)
                    };
                    let units: Vec<_> = input.tokens().iter().map(|unit| unit.range()).collect();
                    let expected: Vec<_> = refs.into_iter().filter(|unit| !is_cut(unit)).collect();
                    assert_eq!(units, expected, "round {round}: {text:?} {selection:?}");
                    assert!(input.tokens().iter().all(|unit| text[unit.range()] == **unit.token().text()));
                });
                cx.update(|window, cx| window.render_frame(cx));
            }
            for (key, reaches) in [("secondary-shift-z", None), ("secondary-z", Some("see @a.ts:1 and #7"))] {
                for _ in 0..50 {
                    press(cx, key);
                }
                let text = input.read_with(cx, |input, _| input.value());
                assert!(reaches.is_none_or(|reaches| *text == *reaches), "round {round}: {text:?}");
                ends.push(text);
            }
            for _ in 0..50 {
                press(cx, "secondary-shift-z");
            }
            assert_eq!(input.read_with(cx, |input, _| input.value()), ends[0], "round {round}");
        }
    }

    #[test]
    fn what_can_be_a_unit_shows_in_the_characters_beside_it() {
        const PIECES: [&str; 14] = [
            "@a.ts:1",
            "#1",
            " ",
            "\n",
            "\r",
            "\u{301}",
            "\u{200d}",
            "\u{600}",
            "\u{93f}",
            "\u{fe0f}",
            "👩",
            "🇪",
            "@\"a\tb\":3",
            "@\"a\u{2028}b\":3",
        ];
        let mut seed = 9_u64;
        let mut random = |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % below
        };
        let mut seen = [0, 0];
        for _ in 0..5_000 {
            let text: String = (0..random(8)).map(|_| PIECES[random(PIECES.len())]).collect();
            for (range, _) in find_refs(&text) {
                let whole =
                    InputContent::new(text.clone()).with_token(range.clone(), unit(&text[range.clone()]));
                assert_eq!(can_be_unit(&text, &range), whole.is_ok(), "{text:?} {range:?}");
                seen[usize::from(whole.is_ok())] += 1;
            }
        }
        assert!(seen.iter().all(|seen| *seen > 500), "{seen:?}");
    }
}
