mod captions;
mod diff;
pub mod layout;
mod page;
mod regions;
mod repeats;
mod run;
mod thumbnail;

pub use captions::{DEFAULT_AGENT, DEFAULT_AGENT_META, caption_changed};
pub use diff::{Change, tree_diff};
pub use page::{PAGE_LIMIT, Pages, write_page};
pub use run::{Check, Run};
pub use thumbnail::{Compression, jpeg};

use crate::classify::Classification;
use crate::model::{ContextId, EdgeKey, EntryRoute, ProfileId, Spec, StateRef};
use run::TraceInput;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Same,
    Changed,
    Inconclusive,
    UnreachedInBase,
    UnreachedInHead,
    UnreachedInBoth,
    Removed,
}

#[derive(Debug, Serialize)]
pub struct Difference {
    pub status: Status,
    pub base: Option<usize>,
    pub head: Option<usize>,
    pub changes: Vec<Change>,
    pub compared: usize,
    pub changed: usize,
    pub one_sided: usize,
    pub paired: bool,
}

#[derive(Debug, Serialize)]
pub struct StateReview {
    pub id: StateRef,
    pub title: String,
    pub entry: bool,
    pub difference: Difference,
}

#[derive(Debug, Serialize)]
pub struct EdgeReview {
    pub key: EdgeKey,
    pub difference: Difference,
}

#[derive(Debug)]
pub struct ContextReview {
    pub title: String,
    pub launch: bool,
}

#[derive(Debug)]
pub struct Review {
    pub base: Run,
    pub head: Run,
    pub contexts: BTreeMap<ContextId, ContextReview>,
    pub states: Vec<StateReview>,
    pub transitions: Vec<EdgeReview>,
}

enum PositionDifference {
    Neither,
    BaseOnly,
    HeadOnly,
    Paired {
        status: Status,
        changes: Vec<Change>,
        looks_different: bool,
        settled: bool,
    },
}

fn reached(check: &Check) -> Option<&run::Capture> {
    check.capture.as_ref().filter(|_| {
        matches!(&check.classification, Some(Classification::Known { state }) if *state == check.expected)
    })
}

fn compare_position(base: &Check, head: &Check, tolerance: u8) -> io::Result<PositionDifference> {
    Ok(match (reached(base), reached(head)) {
        (None, None) => PositionDifference::Neither,
        (Some(_), None) => PositionDifference::BaseOnly,
        (None, Some(_)) => PositionDifference::HeadOnly,
        (Some(left), Some(right)) => {
            let changes = tree_diff(&left.tree, &right.tree);
            let same_bytes = left.digest == right.digest;
            let same_pixels = if same_bytes {
                Ok(true)
            } else {
                left.within_tolerance(right, tolerance)
            };
            let settled = base.screenshot_settled && head.screenshot_settled;
            // Not an error for an undecodable pair here: the status of a tree change needs no pixels.
            let looks_different = !matches!(same_pixels, Ok(true));
            let status = if !changes.is_empty() {
                Status::Changed
            } else if !settled {
                Status::Inconclusive
            } else if same_bytes || (tolerance > 0 && same_pixels?) {
                Status::Same
            } else {
                Status::Changed
            };
            PositionDifference::Paired {
                status,
                changes,
                looks_different,
                settled,
            }
        }
    })
}

fn difference(
    positions: &[usize],
    comparisons: &[PositionDifference],
    removed: bool,
) -> Difference {
    let (mut reached_base, mut reached_head) = (false, false);
    let (mut paired, mut first_changed, mut first_one_sided) = (None, None, None);
    let (mut first_visible, mut first_moving) = (None, None);
    let (mut compared, mut mismatches, mut one_sided) = (0, 0, 0);
    let mut inconclusive = false;
    for &i in positions {
        match &comparisons[i] {
            PositionDifference::Neither => {}
            PositionDifference::BaseOnly | PositionDifference::HeadOnly => {
                if matches!(comparisons[i], PositionDifference::BaseOnly) {
                    reached_base = true;
                } else {
                    reached_head = true;
                }
                first_one_sided.get_or_insert(i);
                one_sided += 1;
            }
            PositionDifference::Paired {
                status,
                looks_different,
                settled,
                ..
            } => {
                (reached_base, reached_head) = (true, true);
                paired.get_or_insert(i);
                if *looks_different && *status == Status::Changed {
                    if *settled {
                        first_visible.get_or_insert(i);
                    } else {
                        first_moving.get_or_insert(i);
                    }
                }
                compared += 1;
                if *status == Status::Changed {
                    first_changed.get_or_insert(i);
                    mismatches += 1;
                }
                inconclusive |= *status == Status::Inconclusive;
            }
        }
    }
    let status = match (reached_base, reached_head) {
        _ if removed => Status::Removed,
        (false, false) => Status::UnreachedInBoth,
        (false, true) => Status::UnreachedInBase,
        (true, false) => Status::UnreachedInHead,
        (true, true) if mismatches != 0 || one_sided != 0 => Status::Changed,
        (true, true) if inconclusive => Status::Inconclusive,
        (true, true) => Status::Same,
    };
    let representative = first_visible
        .or(first_moving)
        .or(first_one_sided)
        .or(first_changed)
        .or(paired)
        .or_else(|| positions.first().copied());
    let changes_at = |position: Option<usize>| match &comparisons[position?] {
        PositionDifference::Paired { changes, .. } => Some(changes.clone()),
        _ => None,
    };
    let shown = changes_at(representative);
    let paired = shown.is_some();
    let changes = shown
        .or_else(|| changes_at(first_changed))
        .unwrap_or_default();
    Difference {
        status,
        base: representative,
        head: representative,
        changes,
        compared,
        changed: mismatches,
        one_sided,
        paired,
    }
}

pub fn compare(
    spec: &Spec,
    base_dir: &Path,
    head_dir: &Path,
    base_flows: Option<&Spec>,
) -> io::Result<Review> {
    let base = Run::load(spec, base_dir)?;
    let head = Run::load(spec, head_dir)?;
    if base.provenance.profile != head.provenance.profile {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "base and head traces use different profiles",
        ));
    }
    compare_runs(spec, base, head, base_flows)
}

fn names_content(revision: &str) -> bool {
    !revision.trim().is_empty() && !revision.ends_with("-dirty")
}

fn traces(dirs: &[&Path], side: &str) -> io::Result<BTreeMap<ProfileId, TraceInput>> {
    let mut traces: BTreeMap<ProfileId, TraceInput> = BTreeMap::new();
    for dir in dirs {
        let trace = TraceInput::read(dir)?;
        let id = trace.profile().clone();
        if let Some((other, first)) = traces.iter().next()
            && first.app_sha() != trace.app_sha()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{side} traces come from different app revisions: {} for profile {other}, {} for profile {id}",
                    first.app_sha(),
                    trace.app_sha()
                ),
            ));
        }
        if let Some((other, _)) = traces.iter().next()
            && !names_content(trace.app_sha())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{side} traces for profiles {other} and {id} record the app revision {:?}, which names no content, so they may come from different builds; capture them again",
                    trace.app_sha()
                ),
            ));
        }
        if traces.insert(id.clone(), trace).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("duplicate {side} trace for profile {id}"),
            ));
        }
    }
    Ok(traces)
}

pub fn compare_profiles(
    spec: &Spec,
    base_dirs: &[&Path],
    head_dirs: &[&Path],
    base_flows: Option<&Spec>,
) -> io::Result<Vec<Review>> {
    let base = traces(base_dirs, "base")?;
    let head = traces(head_dirs, "head")?;
    for (given, other, missing) in [(&base, &head, "head"), (&head, &base, "base")] {
        if let Some(id) = given.keys().find(|id| !other.contains_key(*id)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("profile {id} has no {missing} trace"),
            ));
        }
    }
    let pairs = base
        .into_values()
        .zip(head.into_values())
        .map(|(base, head)| Ok((Run::from_trace(spec, base)?, Run::from_trace(spec, head)?)))
        .collect::<io::Result<Vec<_>>>()?;
    if let Some((first, _)) = pairs.first()
        && let Some((other, _)) = pairs.iter().find(|(run, _)| run.contexts != first.contexts)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "profiles {} and {} were captured over different contexts; capture every profile with the same CONTEXT",
                first.provenance.profile, other.provenance.profile
            ),
        ));
    }
    pairs
        .into_iter()
        .map(|(base, head)| compare_runs(spec, base, head, base_flows))
        .collect()
}

fn compare_runs(
    spec: &Spec,
    base: Run,
    head: Run,
    base_flows: Option<&Spec>,
) -> io::Result<Review> {
    if base.plan_digest != head.plan_digest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "base and head traces come from different plans; capture both with head's flows",
        ));
    }
    let (profile, runner) = (&head.provenance.profile, &head.provenance.runner_sha);
    if base.provenance.runner_sha != *runner {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "base and head traces of profile {profile} come from different runner builds: {} and {runner}; capture both with head's runner",
                base.provenance.runner_sha
            ),
        ));
    }
    if !names_content(runner) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "base and head traces of profile {profile} record the runner revision {runner:?}, which names no content, so they may come from different builds; capture them again"
            ),
        ));
    }
    let comparisons: Vec<_> = base
        .checks
        .iter()
        .zip(&head.checks)
        .map(|(left, right)| compare_position(left, right, head.profile.tolerance))
        .collect::<io::Result<_>>()?;
    let mut contexts = BTreeMap::new();
    let mut states = BTreeMap::new();
    let mut edges = BTreeMap::new();
    for (flows, removed) in
        std::iter::once((spec, false)).chain(base_flows.map(|flows| (flows, true)))
    {
        for context in flows.contexts.values() {
            contexts
                .entry(context.id.clone())
                .or_insert_with(|| ContextReview {
                    title: context.title.clone(),
                    launch: context
                        .entries
                        .values()
                        .any(|e| matches!(e.route, EntryRoute::Launch(_))),
                });
            for (id, state) in &context.states {
                let key = StateRef {
                    context: context.id.clone(),
                    state: id.clone(),
                };
                states.entry(key.clone()).or_insert_with(|| StateReview {
                    difference: difference(
                        base.states.get(&key).map_or(&[], Vec::as_slice),
                        &comparisons,
                        removed,
                    ),
                    id: key,
                    title: state.title.clone(),
                    entry: context.entries.contains_key(id),
                });
            }
            for edge in &context.transitions {
                let key = &edge.key;
                edges.entry(key.clone()).or_insert_with(|| EdgeReview {
                    key: key.clone(),
                    difference: difference(
                        base.edges.get(key).map_or(&[], Vec::as_slice),
                        &comparisons,
                        removed,
                    ),
                });
            }
        }
    }
    Ok(Review {
        base,
        head,
        contexts,
        states: states.into_values().collect(),
        transitions: edges.into_values().collect(),
    })
}
