use crate::classify::{self, Classification, Fingerprint};
use crate::model::{EdgeKey, Matcher, Profile, Spec, StateRef};
use crate::sha256::hex_digest;
use crate::trace::{Arrival, Provenance, StepOutcome, Trace, Tree};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let bytes =
        fs::read(path).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    serde_json::from_slice(&bytes).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {e}", path.display()),
        )
    })
}

fn artifact(root: &Path, name: &str) -> io::Result<PathBuf> {
    let path = root
        .join(name)
        .canonicalize()
        .map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))?;
    if Path::new(name).is_absolute() || !path.starts_with(root) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("artifact outside trace: {name}"),
        ));
    }
    Ok(path)
}

#[derive(Debug)]
pub(super) struct Capture {
    shot: PathBuf,
    pub digest: String,
    pub tree: Tree,
}

impl Capture {
    pub(super) fn png(&self) -> io::Result<Vec<u8>> {
        let bytes = fs::read(&self.shot)?;
        if hex_digest(&bytes) != self.digest {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("screenshot changed during review: {}", self.shot.display()),
            ));
        }
        Ok(bytes)
    }
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub path: String,
    pub step: usize,
    pub expected: StateRef,
    pub edge: Option<EdgeKey>,
    pub outcome: String,
    pub classification: Option<Classification>,
    pub fingerprint: Option<Fingerprint>,
    pub failed_expectations: Vec<Matcher>,
    pub passed: bool,
    pub screenshot_settled: bool,
    #[serde(skip)]
    pub(super) capture: Option<Capture>,
}

#[derive(Debug)]
pub struct Run {
    pub plan_digest: String,
    pub provenance: Provenance,
    pub checks: Vec<Check>,
    pub(super) states: BTreeMap<StateRef, usize>,
    pub(super) edges: BTreeMap<EdgeKey, usize>,
}

impl Run {
    pub(crate) fn load(spec: &Spec, dir: &Path) -> io::Result<Self> {
        let root = dir
            .canonicalize()
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", dir.display())))?;
        let file = root.join("trace.json");
        let trace: Trace = read_json(&file)?;
        if trace.version != 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} has trace version {}; this flowreview reads version 1",
                    file.display(),
                    trace.version
                ),
            ));
        }
        let profile = spec
            .profiles
            .get(&trace.provenance.profile)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "the trace was captured on profile {}, which the flows do not declare",
                        trace.provenance.profile
                    ),
                )
            })?;
        let mut run = Self {
            plan_digest: trace.plan_digest,
            provenance: trace.provenance,
            checks: Vec::new(),
            states: BTreeMap::new(),
            edges: BTreeMap::new(),
        };
        for path in trace.paths {
            let arrivals = std::iter::once((None, path.launch))
                .chain(path.steps.into_iter().map(|s| (Some(s.edge), s.arrival)));
            for (step, (edge, arrival)) in arrivals.enumerate() {
                let check = inspect(
                    &root,
                    spec,
                    profile,
                    (&path.id, step),
                    &path.entry,
                    edge,
                    &arrival,
                )?;
                let index = run.checks.len();
                if let Some(Classification::Known { state }) = &check.classification {
                    run.states.entry(state.clone()).or_insert(index);
                }
                if let Some(key) = &check.edge {
                    run.edges.entry(key.clone()).or_insert(index);
                }
                run.checks.push(check);
            }
        }
        Ok(run)
    }
}

fn inspect(
    root: &Path,
    spec: &Spec,
    profile: &Profile,
    (path, step): (&str, usize),
    entry: &StateRef,
    edge: Option<EdgeKey>,
    arrival: &Arrival,
) -> io::Result<Check> {
    let expected = edge.as_ref().map_or(entry, |e| &e.to);
    let capture = arrival
        .snapshot
        .as_ref()
        .map(|s| -> io::Result<Capture> {
            let shot = artifact(root, &s.shot)?;
            Ok(Capture {
                digest: hex_digest(&fs::read(&shot)?),
                tree: read_json(&artifact(root, &s.tree)?)?,
                shot,
            })
        })
        .transpose()?;
    let tree = capture.as_ref().map(|c| &c.tree);
    let classification = tree.map(|tree| classify::classify(spec, profile, tree));
    let failed_expectations = spec
        .state(expected)
        .into_iter()
        .flat_map(|s| &s.expect)
        .filter(|m| tree.is_some_and(|t| !classify::matches(m, t)))
        .cloned()
        .collect::<Vec<_>>();
    let passed = arrival.outcome == StepOutcome::Arrived
        && failed_expectations.is_empty()
        && matches!(&classification, Some(Classification::Known { state }) if state == expected);
    Ok(Check {
        path: path.to_owned(),
        step,
        expected: expected.clone(),
        edge,
        outcome: match &arrival.outcome {
            StepOutcome::Arrived => "arrived".into(),
            StepOutcome::TimedOut => "timed_out".into(),
            StepOutcome::NotRun => "not_run".into(),
            StepOutcome::ActionFailed { action, message } => {
                format!("action_failed [{action}]: {message}")
            }
        },
        passed,
        screenshot_settled: arrival.snapshot.as_ref().is_none_or(|s| s.settled),
        failed_expectations,
        fingerprint: tree.map(Fingerprint::of),
        classification,
        capture,
    })
}
