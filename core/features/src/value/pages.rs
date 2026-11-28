//! What the reads of a list, a sorted set and a stream share, as continuing reads (D84): the core reads a page at each
//! call, sends it to the key tab, and keeps where the next page starts, which **Load more** resumes from.

use datardo_shared::feature::{ReadNext, ReadStep};
use datardo_shared::json::{Json, to_json};
use serde::{Deserialize, Serialize};

/// What a call sends to the window: the page read (its rows, its notes, whether more follows), the calls of the read
/// since it was started, which the window leaves a step it already has by, and which run of the tab it is (`tabRun`, as
/// the page gave it).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDelta<P> {
    /// The page read.
    #[serde(flatten)]
    pub page: P,
    /// The calls of the read, this one with them: 1 for the first page of a start, more after **Load more**.
    pub calls: usize,
    /// Which run of the tab this is, as the page started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_run: Option<Json>,
}

/// The calls a read made before this one, as the arguments of a resume carry them; none for a new start.
#[must_use]
pub fn calls_before(args: &Json) -> usize {
    args.get("calls").and_then(Json::as_u64).and_then(|calls| usize::try_from(calls).ok()).unwrap_or(0)
}

/// The arguments of a call, with those changed: the page or the ID the next call starts at, the calls made, the
/// older commands of a sorted set. `resume` is left out: it starts a run, and the next call is not one.
#[must_use]
pub fn args_with(args: &Json, changed: &[(&str, Json)]) -> Json {
    let mut next = args.as_object().cloned().unwrap_or_default();
    next.remove("resume");
    for (name, value) in changed {
        next.insert((*name).to_owned(), value.clone());
    }
    Json::Object(next)
}

/// The step of a call that read `page`: it goes to the window, and the read pauses with the arguments of the next page
/// (`after`, the page or the ID it starts at) while more follows, or ends.
#[must_use]
pub fn page_step<P: Serialize>(args: &Json, page: P, after: Option<(&str, Json)>) -> ReadStep {
    let calls = calls_before(args) + 1;
    let delta = PageDelta { page, calls, tab_run: args.get("tabRun").cloned() };
    let next = match after {
        Some((name, value)) => ReadNext::Pause(args_with(args, &[(name, value), ("calls", Json::from(calls))])),
        None => ReadNext::End,
    };
    ReadStep { delta: to_json(&delta), next }
}

/// The step of a call whose result could not be read as a page: nothing to send, and the end.
#[must_use]
pub fn no_page() -> ReadStep {
    ReadStep { delta: Json::Null, next: ReadNext::End }
}

#[cfg(test)]
pub(crate) mod testing {
    use datardo_shared::feature::{ReadNext, ReadStep};
    use datardo_shared::json::Json;

    /// The arguments a step goes on with: a pause's or a continue's.
    pub(crate) fn args_of(next: &ReadNext) -> Json {
        match next {
            ReadNext::Continue(args) | ReadNext::Pause(args) => args.clone(),
            ReadNext::End => panic!("ended"),
        }
    }

    /// The arguments of **Load more**, as the runner makes them from those a pause kept: `resume: true` and the run of
    /// the tab over them.
    pub(crate) fn resumed(step: &ReadStep) -> Json {
        let ReadNext::Pause(kept) = &step.next else { panic!("not paused: {:?}", step.next) };
        let mut more = kept.clone();
        more["resume"] = Json::Bool(true);
        more
    }
}
