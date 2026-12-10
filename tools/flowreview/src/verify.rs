use crate::classify::{Classification, classify};
use crate::diagnostic::Diagnostic;
use crate::model::{Profile, Spec, StateRef};
use crate::spec;
use crate::trace::{Arrival, StepOutcome, Trace, Tree};
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

pub const TRACE_VERSION: u32 = 1;
const USAGE: &str = "usage: flowreview verify <flows> --trace <dir>";

pub fn verify(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let Some((flows, trace)) = arguments(args) else {
        let _ = writeln!(err, "{USAGE}");
        return ExitCode::from(2);
    };
    let written = match run(Path::new(flows), Path::new(trace), out) {
        Ok(true) => return ExitCode::SUCCESS,
        Ok(false) => Ok(()),
        Err(Failure::Diagnostics(diagnostics)) => diagnostics
            .iter()
            .try_for_each(|diagnostic| writeln!(err, "{diagnostic}"))
            .and_then(|()| writeln!(err, "the flows have {} errors", diagnostics.len())),
        Err(Failure::Message(message)) => writeln!(err, "flowreview: {message}"),
    };
    let _ = written;
    ExitCode::FAILURE
}

enum Failure {
    Diagnostics(Vec<Diagnostic>),
    Message(String),
}

impl From<Vec<Diagnostic>> for Failure {
    fn from(diagnostics: Vec<Diagnostic>) -> Self {
        Self::Diagnostics(diagnostics)
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Message(format!("cannot write the output: {error}"))
    }
}

fn arguments(args: &[String]) -> Option<(&str, &str)> {
    let (mut flows, mut trace) = (None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--trace" if trace.is_none() => trace = Some(args.next()?.as_str()),
            positional if flows.is_none() && !positional.starts_with('-') => {
                flows = Some(positional);
            }
            _ => return None,
        }
    }
    Some((flows?, trace?))
}

fn run(flows: &Path, dir: &Path, out: &mut dyn Write) -> Result<bool, Failure> {
    let spec = spec::load(flows)?;
    let file = dir.join("trace.json");
    let trace: Trace = read_json(&file)?;
    if trace.version != TRACE_VERSION {
        return Err(Failure::Message(format!(
            "{} has trace version {}; this flowreview reads version {TRACE_VERSION}",
            file.display(),
            trace.version
        )));
    }
    if trace.paths.is_empty() {
        return Err(Failure::Message(format!(
            "{} records no paths",
            file.display()
        )));
    }
    let profile = spec
        .profiles
        .get(&trace.provenance.profile)
        .ok_or_else(|| {
            Failure::Message(format!(
                "the trace was captured on profile {}, which the flows do not declare",
                trace.provenance.profile
            ))
        })?;
    let mut verdicts = Vec::new();
    for path in &trace.paths {
        let arrivals = std::iter::once((&path.entry, &path.launch))
            .chain(path.steps.iter().map(|step| (&step.edge.to, &step.arrival)));
        for (step, (expected, arrival)) in arrivals.enumerate() {
            verdicts.push(Verdict {
                path: &path.id,
                step,
                expected,
                outcome: &arrival.outcome,
                reached: reached(&spec, profile, dir, arrival)?,
            });
        }
    }
    for verdict in &verdicts {
        writeln!(out, "{verdict}")?;
    }
    let failed = verdicts.iter().filter(|v| !v.passes()).count();
    if failed == 0 {
        writeln!(out, "{} arrivals reached their states", verdicts.len())?;
    } else {
        writeln!(
            out,
            "{failed} of {} arrivals did not reach their states",
            verdicts.len()
        )?;
    }
    Ok(failed == 0)
}

fn reached(
    spec: &Spec,
    profile: &Profile,
    dir: &Path,
    arrival: &Arrival,
) -> Result<Option<Classification>, Failure> {
    let Some(snapshot) = &arrival.snapshot else {
        return Ok(None);
    };
    let tree: Tree = read_json(&dir.join(&snapshot.tree))?;
    Ok(Some(classify(spec, profile, &tree)))
}

fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Result<T, Failure> {
    let bytes = fs::read(file)
        .map_err(|error| Failure::Message(format!("cannot read {}: {error}", file.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| Failure::Message(format!("cannot parse {}: {error}", file.display())))
}

struct Verdict<'a> {
    path: &'a str,
    step: usize,
    expected: &'a StateRef,
    outcome: &'a StepOutcome,
    reached: Option<Classification>,
}

impl Verdict<'_> {
    fn passes(&self) -> bool {
        *self.outcome == StepOutcome::Arrived
            && matches!(&self.reached, Some(Classification::Known { state }) if state == self.expected)
    }
}

impl fmt::Display for Verdict<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let verdict = if self.passes() { "ok" } else { "FAIL" };
        write!(
            f,
            "{verdict} {} step {}: expected {}, ",
            self.path, self.step, self.expected
        )?;
        match self.outcome {
            StepOutcome::Arrived => f.write_str("arrived")?,
            StepOutcome::TimedOut => f.write_str("timed_out")?,
            StepOutcome::ActionFailed { action, message } => {
                write!(f, "action_failed at action {action} ({message})")?;
            }
            StepOutcome::NotRun => return f.write_str("not_run"),
        }
        match &self.reached {
            None => f.write_str(", no snapshot"),
            Some(Classification::Known { state }) => write!(f, ", reached {state}"),
            Some(Classification::Ambiguous { states }) => {
                let states: Vec<String> = states.iter().map(ToString::to_string).collect();
                write!(f, ", reached an ambiguous screen: {}", states.join(", "))
            }
            Some(Classification::Unknown { fingerprint }) => {
                let pairs: Vec<String> = fingerprint
                    .pairs()
                    .map(|(role, id)| format!("{role}:{id}"))
                    .collect();
                write!(f, ", reached an unknown screen [{}]", pairs.join(", "))
            }
        }
    }
}
