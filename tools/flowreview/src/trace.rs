use crate::model::{EdgeKey, Matcher, ProfileId, Role, StateRef, Toolchain};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trace {
    pub version: u32,
    pub plan_digest: String,
    pub provenance: Provenance,
    pub paths: Vec<PathTrace>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub app_sha: String,
    pub runner_sha: String,
    pub toolchain: Toolchain,
    pub profile: ProfileId,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathTrace {
    pub id: String,
    pub entry: StateRef,
    pub launch: Arrival,
    pub steps: Vec<StepTrace>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepTrace {
    pub edge: EdgeKey,
    pub reach: Vec<Reach>,
    #[serde(default)]
    pub wait_trees: BTreeMap<String, String>,
    pub arrival: Arrival,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arrival {
    pub outcome: StepOutcome,
    pub snapshot: Option<Snapshot>,
    pub forbidden_tree: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StepOutcome {
    Arrived,
    TimedOut,
    ActionFailed { action: usize, message: String },
    NotRun,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub shot: String,
    pub tree: String,
    #[serde(default = "settled_by_default")]
    pub settled: bool,
}

const fn settled_by_default() -> bool {
    true
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reach {
    pub action: usize,
    pub tactic: ReachTactic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReachTactic {
    Scroll,
    MenuPage,
    SwipeUp,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    pub root: Element,
    pub probes: Vec<ProbeResult>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Element {
    pub role: Role,
    pub id: Option<String>,
    pub label: String,
    pub value: Option<String>,
    pub enabled: bool,
    pub selected: bool,
    pub frame: Rect,
    #[serde(default)]
    pub children: Vec<Element>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeResult {
    pub matcher: Matcher,
    pub matched: u32,
    pub hittable: u32,
}
