//! Messages: what comes with them, and the Markdown of answers.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use gpui_kit::{MouseButton, point, px, size};
use pi_code_client::protocol::{Git, GitStatus};
use pi_code_client::user_message::format_file_block;
use serde_json::{Value, json};

use super::composer::png;
use super::recording::Recording;
use super::transcript::{draw, jump, scroll};
use super::turns::user;
use super::*;
use crate::views::renders::{DOWNLOADED, DOWNLOADS, IMAGES, LINES};

/// Opens a conversation of these messages, scrolled to its start.
fn open<'a>(
    messages: &[Value],
    cx: &'a mut TestAppContext,
) -> (Harness, Entity<Store>, &'a mut VisualTestContext) {
    let recording = Recording::messages(messages);
    let harness = Harness::start(&[recording.path()]);
    let (store, cx) = open_window(&harness, cx);
    cx.simulate_resize(size(px(1200.), px(1000.)));
    select(&store, cx, harness.conversations[0].id());
    jump(&store, cx, 0);
    (harness, store, cx)
}

fn answer(text: &str) -> Value {
    super::turns::answer(2000, json!([super::turns::text(text)]))
}

/// The text of the rows from `first` to `last`, as it is copied.
fn copied(store: &Entity<Store>, cx: &mut VisualTestContext, first: usize, last: usize) -> String {
    let half = px(688. / 2.);
    let (first, last) = (bounds(store, cx, first), bounds(store, cx, last));
    let start = point(first.center().x - half, first.top() + px(24.));
    let end = point(last.center().x + half, last.bottom() - px(1.));
    drag(cx, start, end).trim_end().to_owned()
}

#[track_caller]
fn click(cx: &mut VisualTestContext, label: &str) {
    draw(cx);
    let place = cx.update(|window, _| window.find_by_label(label).bounds().center());
    cx.simulate_click(place, Default::default());
    cx.run_until_parked();
    draw(cx);
}

const SKILL: &str =
    "<skill name=\"review\" location=\"/s/SKILL.md\">\n# Steps\n\nRead the *diff*.\n</skill>\n\n";
const PR: &str = "<pr number=\"12\" state=\"merged\" title=\"Speed up\" url=\"u\" update=\"true\" length=\"10\">\nBase: main\n</pr>\n";

#[gpui::test]
fn what_is_attached_opens_under_its_line(cx: &mut TestAppContext) {
    let file: String = (0..1000).map(|line| format!("line {line}\n")).collect();
    let files = format_file_block("/repo/src/a.ts", &file) + &format_file_block("b.md", "# B");
    let message = format!("{SKILL}{files}{PR}Compare #12 with @a.ts:3");
    let (_harness, store, cx) = open(&[user(message), answer("Fine")], cx);
    for line in ["/skill:review", "/repo/src/a.ts", "b.md", "#12 Speed up updated · merged"] {
        assert!(shows(cx, line), "{line}");
    }
    let closed = bounds(&store, cx, 0);
    assert_eq!(copied(&store, cx, 0, 1), "Compare #12 with @a.ts:3\nFine");

    click(cx, "b.md");
    assert_eq!(copied(&store, cx, 0, 1), "# B\nCompare #12 with @a.ts:3\nFine");
    click(cx, "b.md");
    assert_eq!(bounds(&store, cx, 0), closed);

    // Of a long one, only what is in sight is drawn, and all of it is copied, without the numbers.
    LINES.set(0);
    click(cx, "/repo/src/a.ts");
    assert!((1..200).contains(&LINES.get()), "{}", LINES.get());
    assert_eq!(copied(&store, cx, 0, 1), format!("{file}Compare #12 with @a.ts:3\nFine"));
    assert!((px(250.)..px(270.)).contains(&(bounds(&store, cx, 0).size.height - closed.size.height)));
    click(cx, "/repo/src/a.ts");
    click(cx, "/skill:review");
    assert_eq!(copied(&store, cx, 0, 1), "Steps\nRead the diff.\n\nCompare #12 with @a.ts:3\nFine");
    click(cx, "/skill:review");
    click(cx, "#12 Speed up updated · merged");
    assert_eq!(copied(&store, cx, 0, 1), "Base: main\nCompare #12 with @a.ts:3\nFine");
}

#[gpui::test]
fn a_long_skill_scrolls_in_its_box(cx: &mut TestAppContext) {
    let content = (0..400).map(|line| format!("Step {line} of the skill\n\n")).collect::<String>();
    let message = SKILL.replace("# Steps", &content) + "Go";
    let (_harness, store, cx) = open(&[user(message), answer("Fine")], cx);
    let closed = bounds(&store, cx, 0).size.height;
    click(cx, "/skill:review");
    draw(cx);
    let opened = bounds(&store, cx, 0);
    // The box and the space under it.
    assert_eq!(opened.size.height - closed, px(260.));
    let shown = copied(&store, cx, 0, 1);
    assert!(shown.starts_with("Step 0 of the skill\nStep 1 of the skill"), "{shown}");
    // With what is out of sight in it.
    assert!(shown.ends_with("Step 399 of the skill\nRead the diff.\n\nGo\nFine"), "{shown}");
}

#[gpui::test]
fn a_long_message_is_clipped_until_it_is_opened(cx: &mut TestAppContext) {
    let text = (0..1000).map(|line| format!("line {line} of a log")).collect::<Vec<_>>().join("\n");
    let (_harness, store, cx) = open(&[user(text.clone()), answer("Fine")], cx);
    let texts = |cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| {
            let rows = rows(store.conversation.as_ref().unwrap());
            rows.filter_map(|row| match &row.kind {
                RowKind::MoreOfUser { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
        })
    };
    assert!(texts(cx).is_empty());
    // The answer, at the end, is under the end of the message.
    jump(&store, cx, 1);
    let button = format!("Show all · {} KB", text.len().div_ceil(1024));
    click(cx, &button);
    assert!(!shows(cx, &button));
    let more = texts(cx);
    assert!(more.len() > 1 && more.iter().all(|text| text.len() <= crate::rows::MESSAGE_PIECE));
    assert!(text.ends_with(&format!("\n{}", more.join("\n"))));

    // The text goes on where the row above ends, and is copied as it was written.
    jump(&store, cx, 1);
    cx.update(|window, cx| scroll(window, cx, 200.));
    draw(cx);
    assert_eq!(bounds(&store, cx, 0).bottom(), bounds(&store, cx, 1).top());
    let shown = bounds(&store, cx, 1).top();
    let (from, to) = (point(px(500.), shown - px(60.)), point(px(1200.), shown + px(60.)));
    let selected = drag(cx, from, to);
    assert!(selected.lines().count() > 3 && text.contains(&selected), "{selected}");

    jump(&store, cx, more.len() + 1);
    click(cx, "Show less");
    assert!(texts(cx).is_empty());
}

fn image(width: u32, height: u32) -> Value {
    json!({ "type": "image", "mimeType": "image/png", "data": BASE64_STANDARD.encode(png(width, height)) })
}

#[gpui::test]
fn an_image_opens_over_the_window(cx: &mut TestAppContext) {
    let text = json!({ "type": "text", "text": "Look" });
    let (_harness, store, cx) = open(&[user(json!([text, image(2000, 1000), image(30, 90)]))], cx);
    let size_of = |cx: &mut VisualTestContext, label: &str| {
        cx.update(|window, _| window.find_by_label(label).bounds().size)
    };
    let thumbnail = size(px(80.), px(80.));
    assert_eq!((size_of(cx, "Image 1"), size_of(cx, "Image 2")), (thumbnail, thumbnail));
    assert_eq!(IMAGES.get(), 2);

    click(cx, "Image 1");
    let is_open = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        shows(cx, "Image")
    };
    assert!(is_open(cx));
    assert_eq!(size_of(cx, "Image"), size(px(1104.), px(552.)));
    assert_eq!(IMAGES.get(), 3);
    press(cx, "escape");
    assert!(!is_open(cx));
    assert_eq!(IMAGES.get(), 2);
    type_text(cx, "typed");
    assert_eq!(draft_text(&store, cx), "typed", "the composer has the focus again");

    click(cx, "Image 2");
    assert!(is_open(cx));
    // No larger than it is.
    assert_eq!(size_of(cx, "Image"), size(px(30.), px(90.)));
    click(cx, "Image");
    assert!(!is_open(cx));
}

#[gpui::test]
fn remote_images_load_on_a_click(cx: &mut TestAppContext) {
    let text = "A ![chart](https://tracker.example/pixel.png?u=1), ![plain](http://insecure.example/x.png) and \
        [![badge](https://badge.example/b.png)](https://link.example).\n\n\
        <img src=\"https://raw.example/a.png\" alt=\"raw\">\n\n\
        <p><img src=\"https://raw.example/b.png\"></p>\n\n![by reference][1]\n\n\
        [1]: https://reference.example/r.png";
    let (_harness, _store, cx) = open(&[user("Go"), answer(text)], cx);
    let load = |name: &str, host: &str| format!("Load image “{name}” from {host}");
    let images = [("chart", "tracker.example"), ("badge", "badge.example"), ("raw", "raw.example")];
    for (name, host) in images {
        assert!(shows(cx, &load(name, host)), "{name}");
    }
    assert!(DOWNLOADS.with_borrow(Vec::is_empty), "none on its own");

    DOWNLOADED.set(Some(png(40, 20)));
    click(cx, &load("chart", "tracker.example"));
    assert!(shows(cx, "chart"));
    assert_eq!(IMAGES.get(), 1);
    // It is in a link, which isn't followed.
    click(cx, &load("badge", "badge.example"));
    assert_eq!(cx.opened_url(), None);
    // One that isn't an image.
    DOWNLOADED.set(None);
    click(cx, &load("raw", "raw.example"));
    assert!(!shows(cx, &load("raw", "raw.example")));
    assert!(shows(cx, "Reload image “raw” from raw.example"));
    let urls =
        ["https://tracker.example/pixel.png?u=1", "https://badge.example/b.png", "https://raw.example/a.png"];
    assert_eq!(DOWNLOADS.take(), urls);
    assert_eq!(IMAGES.get(), 2);
}

#[gpui::test]
fn each_image_of_a_text_is_its_own(cx: &mut TestAppContext) {
    let tag = |name: &str| format!("<img src=\"https://a.example/{name}.png\" alt=\"{name}\">");
    let text = ["one", "two", "cut"].map(tag).join("\n\n");
    let (_harness, _store, cx) = open(&[user("Go"), answer(&text)], cx);
    let load = |cx: &mut VisualTestContext, verb: &str, name: &str, file: Option<Vec<u8>>| {
        DOWNLOADED.set(file);
        click(cx, &format!("{verb} image “{name}” from a.example"));
    };
    let size_of = |cx: &mut VisualTestContext, name: &str| {
        cx.update(|window, _| window.find_by_label(name).bounds().size)
    };
    load(cx, "Load", "one", Some(png(40, 20)));
    // One that fails can be asked for again.
    load(cx, "Load", "two", None);
    load(cx, "Reload", "two", Some(png(60, 90)));
    assert_eq!(size_of(cx, "one"), size(px(40.), px(20.)));
    assert_eq!(size_of(cx, "two"), size(px(60.), px(90.)));
    assert_eq!(IMAGES.get(), 2);

    // One whose start alone is an image's keeps its place and says so.
    let mut cut = png(400, 200);
    cut.truncate(60);
    load(cx, "Load", "cut", Some(cut));
    assert_eq!(size_of(cx, "cut"), size(px(400.), px(200.)));
    assert!(shows(cx, "An image that can't be shown"));
}

const MARKDOWN: &str = "# Title\n\nSome **bold** `code`, see @src/a.ts:3\nand #12.\n\n- one\n- two\n\n\
    ```ts\nconst a = 1;\nconst b = 2;\n```\n\n| a | b |\n|---|---|\n| 1 | @b.ts:4 |\n\n> quoted\n\nEnd";

#[gpui::test]
fn an_answer_is_copied_without_what_is_around_it(cx: &mut TestAppContext) {
    let (_harness, store, cx) = open(&[user("Go"), answer(MARKDOWN), user("Thanks")], cx);
    assert!(shows(cx, "Copy code"));
    let expected = "Title\nSome bold code, see @src/a.ts:3\nand #12.\none\ntwo\n\
        const a = 1;\nconst b = 2;\na b\n1 @b.ts:4\n\nquoted\n\nEnd\n\nThanks";
    let shown = copied(&store, cx, 1, 3);
    assert_eq!(shown, expected);

    click(cx, "Copy code");
    let clipboard = |cx: &mut VisualTestContext| cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(clipboard(cx).as_deref(), Some("const a = 1;\nconst b = 2;"));
    click(cx, "Copy response");
    assert_eq!(clipboard(cx).as_deref(), Some(MARKDOWN));
}

#[gpui::test]
fn only_safe_links_can_be_followed(cx: &mut TestAppContext) {
    let links =
        ["https://a.example/x", "javascript:alert(1)", "file:///etc/hosts", "src/a.ts", "mailto:a@b.example"];
    let text = links.map(|link| format!("[followed]({link})")).join("\n\n");
    let (_harness, store, cx) = open(&[user("Go"), answer(&text)], cx);
    let top = bounds(&store, cx, 1);
    let line = px(24. + 12.8);
    let mut followed = Vec::new();
    for ix in 0..links.len() {
        let at = point(top.center().x - px(688. / 2. - 10.), top.top() + px(24. + 12.) + line * ix as f32);
        cx.simulate_click(at, Default::default());
        cx.run_until_parked();
        if followed.last() != cx.opened_url().as_ref() {
            followed.extend(cx.opened_url());
        }
    }
    assert_eq!(followed, ["https://a.example/x", "mailto:a@b.example"]);
}

/// Every way that Markdown, or HTML in it, has to link somewhere.
#[gpui::test]
fn nothing_but_pages_and_mail_opens_from_markdown(cx: &mut TestAppContext) {
    let targets = [
        "file:///etc/hosts",
        "javascript:alert(1)",
        "x-app://run",
        "smb://host/x",
        "//host/x",
        "#fn-none",
        "HTTPS://A.EXAMPLE/ok",
    ];
    let forms = |target: &str| {
        [
            format!("[link]({target} \"title\")"),
            format!("[**bold** and `code`]({target})"),
            format!("<{target}>"),
            target.to_owned(),
            format!("<a href=\"{target}\">anchor</a> in a line"),
            format!("<div><a href=\"{target}\">block</a></div>"),
            format!("[![image](http://a.example/x.png)]({target})"),
            format!("| cell |\n|---|\n| [cell]({target}) |"),
            format!("- [item]({target})"),
            format!("[by reference][{target}]\n\n[{target}]: {target}"),
        ]
        .join("\n\n")
    };
    let answers = targets.iter().flat_map(|target| [user("Go"), answer(&forms(target))]);
    let (_harness, store, cx) = open(&answers.collect::<Vec<_>>(), cx);
    let mut opened = Vec::new();
    for ix in 0..targets.len() {
        // The message, the answer, its footer.
        let row_ix = ix * 3 + 1;
        jump(&store, cx, row_ix);
        let row = bounds(&store, cx, row_ix);
        let mut y = row.top() + px(24.);
        while y < row.bottom() {
            for x in [6., 20., 40.] {
                let at = point(row.center().x - px(688. / 2.) + px(x), y);
                for button in [MouseButton::Left, MouseButton::Middle] {
                    cx.simulate_mouse_down(at, button, Default::default());
                    cx.simulate_mouse_up(at, button, Default::default());
                    opened.extend(cx.opened_url());
                    cx.update(|_, cx| cx.open_url(""));
                }
            }
            y += px(6.);
        }
    }
    opened.sort();
    opened.dedup();
    assert_eq!(opened, ["", "https://a.example/ok"]);
}

#[gpui::test]
fn pull_requests_open_on_github_once_the_repository_is_known(cx: &mut TestAppContext) {
    let text = "Fixed in #12, https://github.com/octo/repo/pull/7 and `#5`. Not #6x.";
    let (_harness, store, cx) = open(&[user("Go"), answer(text)], cx);
    assert!(!shows(cx, "Open #12 on GitHub"));
    store.update(cx, |store, cx| {
        let session = store.conversation.as_mut().unwrap().session.as_mut().unwrap();
        session.git_status =
            Git::Repository(GitStatus { branch: None, dirty: false, repo: Some("octo/repo".into()) });
        cx.notify();
    });
    cx.run_until_parked();
    for number in [12, 7, 5] {
        assert!(shows(cx, &format!("Open #{number} on GitHub")), "{number}");
    }
    click(cx, "Open #7 on GitHub");
    assert_eq!(cx.opened_url().as_deref(), Some("https://github.com/octo/repo/pull/7"));
    assert_eq!(copied(&store, cx, 1, 1), text.replace('`', ""));
}

#[gpui::test]
fn commands_and_summaries_open(cx: &mut TestAppContext) {
    let bash = |command: &str, output: &str, exit: i32| json!({ "role": "bashExecution", "command": command, "output": output, "exitCode": exit });
    let long: String = (1..=13).map(|line| format!("error {line}\n")).collect();
    let messages = [
        user("Go"),
        bash("built", "fine\n", 0),
        bash("broke", "boom\n", 2),
        bash("broke at length", &long, 2),
        json!({ "role": "compactionSummary", "summary": "## Goal\n\nMake *it* work", "tokensBefore": 123456 }),
        json!({ "role": "branchSummary", "summary": "Tried", "fromId": "m0" }),
        answer("Fine"),
    ];
    let (_harness, store, cx) = open(&messages, cx);
    let open = |cx: &mut VisualTestContext| {
        store.read_with(cx, |store, _| {
            let rows = rows(store.conversation.as_ref().unwrap());
            rows.skip(1).take(5).map(|row| row.open == Some(true)).collect::<Vec<_>>()
        })
    };
    assert_eq!(open(cx), [false, true, false, false, false]);
    for line in [
        "$ built",
        "$ broke exit 2",
        "$ broke at length exit 2",
        "Context compacted (123k tokens)",
        "Branch summary",
    ] {
        click(cx, line);
    }
    assert_eq!(open(cx), [true, false, true, true, true]);
    let text = copied(&store, cx, 1, 5);
    assert!(
        text.starts_with("fine\nerror 1\n") && text.ends_with("error 13\nGoal\nMake it work\n\nTried"),
        "{text}"
    );
}
