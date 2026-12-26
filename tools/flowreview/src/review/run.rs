use crate::classify::{self, Classification, Fingerprint, PathClassificationScopes};
use crate::model::{Action, ContextId, EdgeKey, Matcher, Profile, ProfileId, Spec, StateRef};
use crate::plan::{self, Plan, PlannedStep};
use crate::sha256::hex_digest;
use crate::trace::{Arrival, Element, Provenance, StepOutcome, Trace, Tree};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use zune_png::PngDecoder;
use zune_png::error::PngDecodeErrors;
use zune_png::zune_core::bytestream::ZCursor;
use zune_png::zune_core::options::DecoderOptions;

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

const PNG_SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";
// Not every chunk: zune-png inflates iCCP and zTXt metadata without a limit.
const SAMPLE_CHUNKS: [&[u8; 4]; 5] = [b"IHDR", b"PLTE", b"tRNS", b"IDAT", b"IEND"];

#[derive(PartialEq, Eq)]
pub(super) struct PngHeader {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) depth: u8,
    pub(super) color: u8,
}

pub(super) struct SamplePng {
    pub(super) header: PngHeader,
    bytes: Vec<u8>,
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg())
        })
    })
}

pub(super) fn sample_png(bytes: &[u8]) -> Result<SamplePng, PngDecodeErrors> {
    let mut rest = bytes.strip_prefix(&PNG_SIGNATURE).ok_or("not a PNG")?;
    let mut kept = PNG_SIGNATURE.to_vec();
    let mut header = None;
    loop {
        let (length, _) = rest.split_first_chunk::<4>().ok_or("truncated PNG chunk")?;
        let size = usize::try_from(u32::from_be_bytes(*length))
            .ok()
            .and_then(|length| length.checked_add(12))
            .ok_or("PNG chunk too long")?;
        let (chunk, next) = rest.split_at_checked(size).ok_or("truncated PNG chunk")?;
        let (kind_and_data, crc) = chunk
            .get(4..)
            .and_then(<[u8]>::split_last_chunk::<4>)
            .ok_or("truncated PNG chunk")?;
        let kind = kind_and_data.get(..4).ok_or("truncated PNG chunk")?;
        // Not only the kept chunks: a dropped chunk is still part of the file that must be intact.
        if crc32(kind_and_data) != u32::from_be_bytes(*crc) {
            return Err("PNG chunk CRC mismatch".into());
        }
        if (kind == b"IHDR") == header.is_some() {
            return Err("PNG must start with exactly one header".into());
        }
        if kind == b"IHDR" {
            let data: &[u8; 13] = chunk
                .get(8..21)
                .and_then(|data| data.try_into().ok())
                .filter(|_| size == 25)
                .ok_or("invalid PNG header")?;
            let [w0, w1, w2, w3, h0, h1, h2, h3, depth, color, ..] = *data;
            header = Some(PngHeader {
                width: u32::from_be_bytes([w0, w1, w2, w3]),
                height: u32::from_be_bytes([h0, h1, h2, h3]),
                depth,
                color,
            });
        }
        if SAMPLE_CHUNKS.iter().any(|sample| sample.as_slice() == kind) {
            kept.extend_from_slice(chunk);
        }
        // Not past IEND: zune-png stops there, so a later chunk must not change the header.
        if kind == b"IEND" {
            break;
        }
        rest = next;
    }
    Ok(SamplePng {
        header: header.ok_or("missing PNG header")?,
        bytes: kept,
    })
}

pub(super) fn decode_samples(png: &SamplePng) -> Result<Vec<u8>, PngDecodeErrors> {
    // Not png_set_add_alpha_channel: in zune-png 0.5.2 it overwrites the alpha that tRNS sets for RGB and gray.
    let options = DecoderOptions::default()
        .png_set_confirm_crc(true)
        .inflate_set_confirm_adler(true);
    let mut decoder = PngDecoder::new_with_options(ZCursor::new(png.bytes.as_slice()), options);
    decoder.decode_headers()?;
    let size = decoder
        .output_buffer_size()
        .ok_or("invalid PNG sample count")?;
    let mut samples = vec![0; size];
    decoder.decode_into(&mut samples)?;
    Ok(samples)
}

fn with_opaque_alpha(samples: &[u8], channels: usize) -> Vec<u8> {
    samples
        .chunks_exact(channels)
        .flat_map(|pixel| pixel.iter().copied().chain([u8::MAX]))
        .collect()
}

fn with_same_channels(left: Vec<u8>, right: Vec<u8>, pixels: usize) -> (Vec<u8>, Vec<u8>) {
    let (left_channels, right_channels) = (left.len() / pixels, right.len() / pixels);
    if left_channels > 0 && left_channels + 1 == right_channels {
        (with_opaque_alpha(&left, left_channels), right)
    } else if right_channels > 0 && right_channels + 1 == left_channels {
        (left, with_opaque_alpha(&right, right_channels))
    } else {
        (left, right)
    }
}

pub(super) struct SamplePair {
    pub(super) left: Vec<u8>,
    pub(super) right: Vec<u8>,
    pub(super) width: usize,
    pub(super) height: usize,
}

impl Capture {
    pub(super) fn png(&self) -> io::Result<Vec<u8>> {
        let bytes = fs::read(&self.shot)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", self.shot.display())))?;
        if hex_digest(&bytes) != self.digest {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("screenshot changed during review: {}", self.shot.display()),
            ));
        }
        Ok(bytes)
    }

    fn decoding<T>(&self, result: Result<T, PngDecodeErrors>) -> io::Result<T> {
        result.map_err(|e| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {e}", self.shot.display()),
            )
        })
    }

    pub(super) fn sample_pair(&self, other: &Self) -> io::Result<Option<SamplePair>> {
        let (left_bytes, right_bytes) = (self.png()?, other.png()?);
        let left = self.decoding(sample_png(&left_bytes))?;
        let right = other.decoding(sample_png(&right_bytes))?;
        if left.header != right.header || left.header.depth != 8 {
            return Ok(None);
        }
        let (Ok(width), Ok(height)) = (
            usize::try_from(left.header.width),
            usize::try_from(left.header.height),
        ) else {
            return Ok(None);
        };
        let Some(pixels) = width.checked_mul(height).filter(|&pixels| pixels > 0) else {
            return Ok(None);
        };
        let (left_samples, right_samples) = with_same_channels(
            self.decoding(decode_samples(&left))?,
            other.decoding(decode_samples(&right))?,
            pixels,
        );
        Ok(
            (left_samples.len() == right_samples.len()).then_some(SamplePair {
                left: left_samples,
                right: right_samples,
                width,
                height,
            }),
        )
    }

    pub(super) fn within_tolerance(&self, other: &Self, tolerance: u8) -> io::Result<bool> {
        Ok(self.sample_pair(other)?.is_some_and(|pair| {
            pair.left
                .iter()
                .zip(&pair.right)
                .all(|(a, b)| a.abs_diff(*b) <= tolerance)
        }))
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
    pub forbidden_elements: Vec<ForbiddenElement>,
    pub wait_failures: Vec<WaitFailure>,
    pub passed: bool,
    pub screenshot_settled: bool,
    #[serde(skip)]
    pub(super) capture: Option<Capture>,
}

#[derive(Debug, Serialize)]
pub struct ForbiddenElement {
    pub matcher: Matcher,
    pub tree: String,
}

#[derive(Debug, Serialize)]
pub struct WaitFailure {
    pub action: usize,
    pub matcher: Matcher,
    pub tree: String,
    pub problem: &'static str,
}

#[derive(Debug)]
pub struct Run {
    pub plan_digest: String,
    pub provenance: Provenance,
    pub profile: Profile,
    pub contexts: Vec<ContextId>,
    pub checks: Vec<Check>,
    pub(super) states: BTreeMap<StateRef, Vec<usize>>,
    pub(super) edges: BTreeMap<EdgeKey, Vec<usize>>,
}

fn matching_plan(spec: &Spec, profile: &Profile, trace: &Trace, file: &Path) -> io::Result<Plan> {
    let all: Vec<_> = spec.contexts.values().collect();
    for contexts in std::iter::once(all.as_slice()).chain(all.iter().map(std::slice::from_ref)) {
        let Ok(plan) = plan::plan(spec, contexts, profile) else {
            continue;
        };
        if hex_digest(&plan::render(&plan)?) != trace.plan_digest {
            continue;
        }
        let paths_match = plan.paths.len() == trace.paths.len()
            && plan
                .paths
                .iter()
                .zip(&trace.paths)
                .all(|(planned, recorded)| {
                    planned.id == recorded.id
                        && planned.entry == recorded.entry
                        && planned
                            .steps
                            .iter()
                            .map(|step| &step.edge)
                            .eq(recorded.steps.iter().map(|step| &step.edge))
                });
        if paths_match {
            return Ok(plan);
        }
        break;
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{} was captured from other flows and must be captured again",
            file.display()
        ),
    ))
}

pub(super) struct TraceInput {
    root: PathBuf,
    trace: Trace,
}

impl TraceInput {
    pub(super) fn read(dir: &Path) -> io::Result<Self> {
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
        Ok(Self { root, trace })
    }

    pub(super) fn profile(&self) -> &ProfileId {
        &self.trace.provenance.profile
    }

    pub(super) fn app_sha(&self) -> &str {
        &self.trace.provenance.app_sha
    }
}

impl Run {
    pub(crate) fn load(spec: &Spec, dir: &Path) -> io::Result<Self> {
        Self::from_trace(spec, TraceInput::read(dir)?)
    }

    pub(super) fn from_trace(spec: &Spec, input: TraceInput) -> io::Result<Self> {
        let TraceInput { root, trace } = input;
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
        let plan = matching_plan(spec, profile, &trace, &root.join("trace.json"))?;
        let mut run = Self {
            plan_digest: trace.plan_digest,
            provenance: trace.provenance,
            profile: profile.clone(),
            contexts: plan.contexts,
            checks: Vec::new(),
            states: BTreeMap::new(),
            edges: BTreeMap::new(),
        };
        for (planned, recorded) in plan.paths.into_iter().zip(trace.paths) {
            let scopes = PathClassificationScopes::new(spec, profile, &planned.launch);
            let arrivals = std::iter::once((None, &recorded.launch)).chain(
                planned
                    .steps
                    .into_iter()
                    .zip(&recorded.steps)
                    .map(|(step, recorded)| {
                        (Some((step, &recorded.wait_trees)), &recorded.arrival)
                    }),
            );
            for (step, (planned_step, arrival)) in arrivals.enumerate() {
                let check = inspect(
                    &root,
                    spec,
                    &scopes,
                    (&planned.id, step),
                    &planned.entry,
                    planned_step,
                    arrival,
                )?;
                let index = run.checks.len();
                run.states
                    .entry(check.expected.clone())
                    .or_default()
                    .push(index);
                if let Some(key) = &check.edge {
                    run.edges.entry(key.clone()).or_default().push(index);
                }
                run.checks.push(check);
            }
        }
        Ok(run)
    }
}

#[derive(Deserialize)]
struct WaitTree {
    root: Element,
}

fn inspect_waits(
    root: &Path,
    (path, step): (&str, usize),
    planned: &PlannedStep,
    trees: &BTreeMap<String, String>,
    outcome: &StepOutcome,
) -> io::Result<Vec<WaitFailure>> {
    let completed = match outcome {
        StepOutcome::Arrived | StepOutcome::TimedOut => planned.actions.len(),
        StepOutcome::ActionFailed { action, .. } => *action,
        StepOutcome::NotRun => 0,
    };
    let invalid = |problem: &str| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {path} step {step}: {problem}", root.display()),
        )
    };
    let mut remaining = trees.keys().map(String::as_str).collect::<BTreeSet<_>>();
    let mut failures = Vec::new();
    for (action, planned) in planned.actions.iter().take(completed).enumerate() {
        let Action::Wait {
            target,
            present,
            forbid,
            expect,
        } = planned
        else {
            continue;
        };
        if forbid.is_empty() && expect.is_empty() {
            continue;
        }
        let key = action.to_string();
        let file = trees
            .get(&key)
            .ok_or_else(|| invalid(&format!("wait action {action} has no saved tree")))?;
        remaining.remove(key.as_str());
        let expected = format!("trees/{path}-{step}-wait{action}.json");
        if *file != expected {
            return Err(invalid(&format!(
                "wait action {action} saved tree is {file:?}, expected {expected:?}"
            )));
        }
        let resolved = artifact(root, file)
            .map_err(|error| invalid(&format!("wait action {action}: {error}")))?;
        if resolved != root.join(file) {
            return Err(invalid(&format!(
                "wait action {action}: {file} resolves to {}",
                resolved.display()
            )));
        }
        let tree: WaitTree = read_json(&resolved)
            .map_err(|error| invalid(&format!("wait action {action}: {error}")))?;
        if classify::contains(&tree.root, target) != *present {
            return Err(invalid(&format!(
                "{file} does not satisfy wait action {action}"
            )));
        }
        for (matchers, forbidden, problem) in [
            (forbid, true, "forbidden element"),
            (expect, false, "unmet expectation"),
        ] {
            failures.extend(
                matchers
                    .iter()
                    .filter(|matcher| classify::contains(&tree.root, matcher) == forbidden)
                    .map(|matcher| WaitFailure {
                        action,
                        matcher: matcher.clone(),
                        tree: file.clone(),
                        problem,
                    }),
            );
        }
    }
    if let Some(action) = remaining.first() {
        return Err(invalid(&format!(
            "unexpected wait tree for action {action:?}"
        )));
    }
    Ok(failures)
}

fn inspect(
    root: &Path,
    spec: &Spec,
    scopes: &PathClassificationScopes,
    (path, step): (&str, usize),
    entry: &StateRef,
    planned: Option<(PlannedStep, &BTreeMap<String, String>)>,
    arrival: &Arrival,
) -> io::Result<Check> {
    let wait_failures = planned
        .as_ref()
        .map(|(planned, trees)| inspect_waits(root, (path, step), planned, trees, &arrival.outcome))
        .transpose()?
        .unwrap_or_default();
    let edge = planned.map(|(step, _)| step.edge);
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
    let classification =
        tree.map(|tree| classify::classify(spec, scopes.for_arrival(spec, expected), tree));
    let state = spec.state(expected);
    let failed_expectations = state
        .into_iter()
        .flat_map(|s| &s.expect)
        .filter(|m| tree.is_some_and(|t| !classify::matches(m, t)))
        .cloned()
        .collect::<Vec<_>>();
    let find_forbidden = |file: &str, tree: &Tree| {
        state
            .into_iter()
            .flat_map(|s| &s.forbid)
            .filter(|matcher| classify::matches(matcher, tree))
            .map(|matcher| ForbiddenElement {
                matcher: matcher.clone(),
                tree: file.to_owned(),
            })
            .collect::<Vec<_>>()
    };
    let mut forbidden_elements = Vec::new();
    if let Some(file) = &arrival.forbidden_tree {
        let evidence = read_json(&artifact(root, file)?)?;
        forbidden_elements = find_forbidden(file, &evidence);
        if forbidden_elements.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{file} contains no forbidden element for {expected}"),
            ));
        }
    }
    if let (Some(snapshot), Some(tree)) = (&arrival.snapshot, tree) {
        forbidden_elements.extend(find_forbidden(&snapshot.tree, tree));
    }
    let passed = arrival.outcome == StepOutcome::Arrived
        && failed_expectations.is_empty()
        && forbidden_elements.is_empty()
        && wait_failures.is_empty()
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
        forbidden_elements,
        wait_failures,
        fingerprint: tree.map(Fingerprint::of),
        classification,
        capture,
    })
}
