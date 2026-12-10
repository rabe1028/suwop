mod captions;
mod diff;
pub mod layout;
mod page;
mod run;

pub use captions::{DEFAULT_AGENT, DEFAULT_AGENT_META, caption_changed};
pub use diff::{Change, tree_diff};
pub use page::write_page;
pub use run::{Check, Run};

use crate::model::{ContextId, EdgeKey, EntryRoute, Spec, StateRef};
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Same,
    Changed,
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

fn difference(
    base: &Run,
    head: &Run,
    a: Option<usize>,
    b: Option<usize>,
    removed: bool,
) -> Difference {
    let left = a.and_then(|i| base.checks[i].capture.as_ref());
    let right = b.and_then(|i| head.checks[i].capture.as_ref());
    let mut changes = Vec::new();
    let status = match (left, right) {
        _ if removed => Status::Removed,
        (None, None) => Status::UnreachedInBoth,
        (None, Some(_)) => Status::UnreachedInBase,
        (Some(_), None) => Status::UnreachedInHead,
        (Some(left), Some(right)) if left.digest != right.digest => {
            changes = tree_diff(&left.tree, &right.tree);
            Status::Changed
        }
        (Some(_), Some(_)) => Status::Same,
    };
    Difference {
        status,
        base: a,
        head: b,
        changes,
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
    if base.plan_digest != head.plan_digest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "base and head traces come from different plans; capture both with head's flows",
        ));
    }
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
                        &base,
                        &head,
                        base.states.get(&key).copied(),
                        head.states.get(&key).copied(),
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
                        &base,
                        &head,
                        base.edges.get(key).copied(),
                        head.edges.get(key).copied(),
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
