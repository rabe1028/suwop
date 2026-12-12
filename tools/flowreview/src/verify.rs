use crate::classify::Classification;
use crate::diagnostic::Diagnostic;
use crate::review::{Check, Run};
use crate::spec;
use std::fmt;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: flowreview verify <flows> --trace <dir> [--settled]";

pub fn verify(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let Some(Arguments {
        flows,
        trace,
        settled,
    }) = arguments(args)
    else {
        let _ = writeln!(err, "{USAGE}");
        return ExitCode::from(2);
    };
    let written = match run(Path::new(flows), Path::new(trace), settled, out) {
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

struct Arguments<'a> {
    flows: &'a str,
    trace: &'a str,
    settled: bool,
}

fn arguments(args: &[String]) -> Option<Arguments<'_>> {
    let (mut flows, mut trace, mut settled) = (None, None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--trace" if trace.is_none() => trace = Some(args.next()?.as_str()),
            "--settled" if !settled => settled = true,
            positional if flows.is_none() && !positional.starts_with('-') => {
                flows = Some(positional);
            }
            _ => return None,
        }
    }
    Some(Arguments {
        flows: flows?,
        trace: trace?,
        settled,
    })
}

fn run(flows: &Path, dir: &Path, settled: bool, out: &mut dyn Write) -> Result<bool, Failure> {
    let spec = spec::load(flows)?;
    let run = Run::load(&spec, dir).map_err(|error| Failure::Message(error.to_string()))?;
    if run.checks.is_empty() {
        return Err(Failure::Message(format!(
            "{} records no paths",
            dir.join("trace.json").display()
        )));
    }
    let mut failed = 0;
    for check in &run.checks {
        let passed = check.passed && (check.screenshot_settled || !settled);
        failed += usize::from(!passed);
        writeln!(out, "{}", Verdict { check, passed })?;
    }
    if failed == 0 {
        writeln!(out, "{} arrivals passed", run.checks.len())?;
    } else {
        writeln!(out, "{failed} of {} arrivals failed", run.checks.len())?;
    }
    Ok(failed == 0)
}

struct Verdict<'a> {
    check: &'a Check,
    passed: bool,
}

impl fmt::Display for Verdict<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let check = self.check;
        let verdict = if self.passed { "ok" } else { "FAIL" };
        write!(
            f,
            "{verdict} {} step {}: expected {}, {}",
            check.path, check.step, check.expected, check.outcome
        )?;
        match &check.classification {
            None => f.write_str(", no snapshot")?,
            Some(Classification::Known { state }) => write!(f, ", reached {state}")?,
            Some(Classification::Ambiguous { states }) => {
                let states: Vec<String> = states.iter().map(ToString::to_string).collect();
                write!(f, ", reached an ambiguous screen: {}", states.join(", "))?;
            }
            Some(Classification::Unknown { fingerprint }) => {
                let pairs: Vec<String> = fingerprint
                    .pairs()
                    .map(|(role, id)| format!("{role}:{id}"))
                    .collect();
                write!(f, ", reached an unknown screen [{}]", pairs.join(", "))?;
            }
        }
        for matcher in &check.failed_expectations {
            let matcher = serde_json::to_string(matcher).map_err(|_| fmt::Error)?;
            write!(f, ", unmet expectation {matcher}")?;
        }
        for element in &check.forbidden_elements {
            let matcher = serde_json::to_string(&element.matcher).map_err(|_| fmt::Error)?;
            write!(f, ", forbidden element {matcher} in {}", element.tree)?;
        }
        for failure in &check.wait_failures {
            let matcher = serde_json::to_string(&failure.matcher).map_err(|_| fmt::Error)?;
            write!(
                f,
                ", wait action {}: {} {matcher} in {}",
                failure.action, failure.problem, failure.tree
            )?;
        }
        if !check.screenshot_settled {
            f.write_str(", screenshot did not settle")?;
        }
        Ok(())
    }
}
