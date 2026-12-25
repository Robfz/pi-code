//! Texts that grow while they are read: the output of `!` commands and thinking.

use gpui_kit::{point, px};
use serde_json::{Value, json};

use super::transcript::draw;
use super::turns::{Live, user};
use super::*;
use crate::views::renders::WRAPPED;

impl Live<'_> {
    fn print(&mut self, delta: &str) {
        self.event(json!({ "type": "bash_output", "id": "x", "delta": delta, "command": "make" }));
    }

    /// The output that the row of the command has, and its version.
    fn command(&mut self) -> (String, u64) {
        let ix = self.place_of("bash");
        self.conversation(|conversation| {
            let row = conversation.row(ix).unwrap();
            let RowKind::Bash { bash, .. } = &row.kind else { panic!("not a command") };
            (bash.output.to_string(), row.version)
        })
    }

    /// The last of the body's text, from `above` its end.
    fn end_of(&mut self, name: &str, above: f32) -> String {
        let ix = self.place_of(name);
        let row = self.list().bounds_for_item(ix).unwrap();
        let (from, to) = (point(px(17.), px(-above)), point(px(670.), px(-12.)));
        let corner = point(row.center().x - px(344.), row.bottom());
        drag(self.cx, corner + from, corner + to)
    }
}

#[gpui::test]
fn the_end_of_a_commands_output_is_shown_as_it_grows(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    let lines = |from: usize, to: usize| (from..to).map(|ix| format!("line {ix}\n")).collect::<String>();
    live.print(&lines(0, 200_000));
    let (shown, before) = live.command();
    assert!(shown.starts_with("line ") && shown.ends_with("line 199999\n"));
    assert!((64 << 10..128 << 10).contains(&shown.len()), "{}", shown.len());

    // Only what is new is laid out, once for each time that it came.
    WRAPPED.set(0);
    live.print(&lines(200_000, 200_010));
    assert!(WRAPPED.get() <= 12, "{}", WRAPPED.get());
    assert_eq!(live.end_of("bash", 60.).lines().last(), Some("Output truncated"));
    let end = live.end_of("bash", 90.);
    assert!(end.contains("line 200009"), "{end}");

    // It says where all of it is once pi does.
    let done = |more: Value| {
        let mut result = json!({ "output": "", "exitCode": 0, "cancelled": false, "truncated": true });
        result.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        json!({ "type": "bash_done", "id": "x", "result": result, "command": "make" })
    };
    live.event(done(json!({ "fullOutputPath": "/tmp/all.log" })));
    live.click("bash");
    let end = live.end_of("bash", 45.);
    assert_eq!(end.lines().last(), Some("Output truncated · full output in /tmp/all.log"));
    assert_ne!(live.command().1, before);
}

#[gpui::test]
fn that_an_output_was_cut_changes_the_row(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.print("one\n");
    let done = |truncated: bool| {
        let result = json!({ "output": "", "exitCode": 1, "cancelled": false, "truncated": truncated });
        json!({ "type": "bash_done", "id": "x", "result": result, "command": "make" })
    };
    live.event(done(false));
    let height = |live: &mut Live| {
        let ix = live.place_of("bash");
        (live.list().bounds_for_item(ix).unwrap().size.height, live.command().1)
    };
    let whole = height(&mut live);
    live.event(done(true));
    let cut = height(&mut live);
    assert!(cut.0 > whole.0 && cut.1 != whole.1, "{whole:?} {cut:?}");
}

#[gpui::test]
fn thinking_that_is_open_is_laid_out_as_it_grows(cx: &mut TestAppContext) {
    let mut live = Live::start(&[user("Go")], cx);
    live.pi(json!({ "type": "agent_start" }));
    live.pi(json!({ "type": "message_start", "message": { "role": "assistant", "timestamp": 6000 } }));
    let think = |text: &str| {
        let event = json!({ "type": "thinking_delta", "contentIndex": 0, "delta": text });
        json!({ "type": "message_update", "assistantMessageEvent": event })
    };
    let paragraph = "Some thoughts that go on for longer than the column of the transcript is wide, so that \
        they wrap into a second row of it.\n";
    live.pi(think(&paragraph.repeat(300)));
    live.click("thinking");
    let height = |live: &mut Live| {
        let ix = live.place_of("thinking");
        live.list().bounds_for_item(ix).unwrap().size.height
    };
    let before = height(&mut live);
    WRAPPED.set(0);
    live.pi(think(&paragraph.repeat(2)));
    assert!(WRAPPED.get() <= 4, "{}", WRAPPED.get());
    assert_eq!(height(&mut live), before + px(4. * 20.));
    // As if it had come whole, in any width.
    live.cx.simulate_resize(gpui_kit::size(px(900.), px(700.)));
    live.settle();
    live.pi(think("The end.\n"));
    draw(live.cx);
    let grown = height(&mut live);
    live.click("thinking");
    live.click("thinking");
    assert_eq!(height(&mut live), grown);
}
