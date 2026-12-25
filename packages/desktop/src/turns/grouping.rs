//! Exploration groups: consecutive calls that only read, in one row. And the fold of a finished
//! turn's work. A port of `transcript/grouping.ts`.

use super::{Step, StepKind};

/// What each exploration tool counts as in a group's label.
fn noun(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "read" => "file",
        "grep" | "find" => "search",
        "ls" => "listing",
        "web_search" | "source_check" => "web search",
        "fetch_content" | "get_search_content" => "page",
        _ => return None,
    })
}

/// In the order of the label, with their plurals.
const NOUNS: [(&str, &str); 5] = [
    ("file", "files"),
    ("search", "searches"),
    ("listing", "listings"),
    ("web search", "web searches"),
    ("page", "pages"),
];

#[derive(Debug)]
pub enum Item<'a> {
    Step(&'a Step),
    /// Two or more exploration calls, with the thinking between them.
    Group(Vec<&'a Step>),
}

/// The run of exploration calls being read.
#[derive(Default)]
struct Run<'a> {
    steps: Vec<&'a Step>,
    calls: usize,
    /// The thinking after the last call: in the group only if another call follows.
    trailing: Vec<&'a Step>,
}

impl<'a> Run<'a> {
    fn end(&mut self, items: &mut Vec<Item<'a>>) {
        let run = std::mem::take(self);
        if run.calls >= 2 {
            items.push(Item::Group(run.steps));
        } else {
            items.extend(run.steps.into_iter().map(Item::Step));
        }
        items.extend(run.trailing.into_iter().map(Item::Step));
    }
}

/// Folds runs of exploration calls into groups. A lone call, a failed one, and the thinking around a
/// run stay as they are; anything else ends the run.
pub fn group_steps<'a>(
    steps: impl IntoIterator<Item = &'a Step>,
    has_failed: impl Fn(&str) -> bool,
) -> Vec<Item<'a>> {
    let mut items = Vec::new();
    let mut run = Run::default();
    for step in steps {
        match &step.kind {
            StepKind::Tool(call) if noun(&call.name).is_some() && !has_failed(&step.key) => {
                run.steps.append(&mut run.trailing);
                run.steps.push(step);
                run.calls += 1;
            }
            StepKind::Thinking(_) if run.calls > 0 => run.trailing.push(step),
            _ => {
                run.end(&mut items);
                items.push(Item::Step(step));
            }
        }
    }
    run.end(&mut items);
    items
}

/// The group's calls by kind: "3 files, 2 searches, 1 web search".
pub fn group_count_label<'a>(steps: impl IntoIterator<Item = &'a Step>) -> String {
    let nouns: Vec<&str> = steps
        .into_iter()
        .filter_map(|step| match &step.kind {
            StepKind::Tool(call) => noun(&call.name),
            _ => None,
        })
        .collect();
    let counts = NOUNS.iter().filter_map(|(one, many)| {
        let count = nouns.iter().filter(|noun| *noun == one).count();
        (count > 0).then(|| format!("{count} {}", if count == 1 { one } else { many }))
    });
    counts.collect::<Vec<_>>().join(", ")
}

/// Splits a finished turn into its work (thinking, tools and the texts before the last of them) and
/// what stays in sight: the final text and every other step.
pub fn fold_steps(steps: &[Step]) -> (Vec<&Step>, Vec<&Step>) {
    let end = work_end(steps);
    let (mut work, mut rest) = (Vec::new(), Vec::new());
    for (ix, step) in steps.iter().enumerate() {
        let is_work = match step.kind {
            StepKind::Thinking(_) | StepKind::Tool(_) => true,
            StepKind::Text { .. } => ix < end,
            StepKind::Stop(_) | StepKind::Entry(_) => false,
        };
        if is_work { work.push(step) } else { rest.push(step) }
    }
    (work, rest)
}

/// Where the steps after the last thinking or tool step begin: the final text is among them.
pub(super) fn work_end(steps: &[Step]) -> usize {
    let is_work = |step: &Step| matches!(step.kind, StepKind::Thinking(_) | StepKind::Tool(_));
    steps.iter().rposition(is_work).map_or(0, |ix| ix + 1)
}
