use crate::diagnostic::{self, Diagnostic};
use crate::model::{Context, Profile, Spec};
use crate::plan::{self, Plan};
use crate::spec;
use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

const CHECK_USAGE: &str = "usage: flowreview check <flows>";
const PROFILES_USAGE: &str = "usage: flowreview profiles <flows>";
const PLAN_USAGE: &str = "usage: flowreview plan <flows> [--context <id>] --profile <id>";

pub fn check(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let result = match args {
        [dir] => run_check(Path::new(dir), out),
        _ => Err(Failure::Usage(CHECK_USAGE)),
    };
    finish(err, result)
}

pub fn profiles(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let result = match args {
        [dir] => run_profiles(Path::new(dir), out),
        _ => Err(Failure::Usage(PROFILES_USAGE)),
    };
    finish(err, result)
}

pub fn plan(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> ExitCode {
    let result = match plan_arguments(args) {
        Some((dir, context, profile)) => run_plan(Path::new(dir), context, profile, out),
        None => Err(Failure::Usage(PLAN_USAGE)),
    };
    finish(err, result)
}

enum Failure {
    Usage(&'static str),
    Diagnostics(Vec<Diagnostic>),
    Message(String),
    Output(io::Error),
}

impl From<Vec<Diagnostic>> for Failure {
    fn from(diagnostics: Vec<Diagnostic>) -> Self {
        Self::Diagnostics(diagnostics)
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Output(error)
    }
}

fn finish(err: &mut dyn Write, result: Result<(), Failure>) -> ExitCode {
    let written = match result {
        Ok(()) => return ExitCode::SUCCESS,
        Err(Failure::Usage(usage)) => {
            let _ = writeln!(err, "{usage}");
            return ExitCode::from(2);
        }
        Err(Failure::Diagnostics(diagnostics)) => diagnostics
            .iter()
            .try_for_each(|diagnostic| writeln!(err, "{diagnostic}"))
            .and_then(|()| writeln!(err, "{} found", count(diagnostics.len(), "error"))),
        Err(Failure::Message(message)) => writeln!(err, "flowreview: {message}"),
        Err(Failure::Output(error)) => {
            writeln!(err, "flowreview: cannot write the output: {error}")
        }
    };
    let _ = written;
    ExitCode::FAILURE
}

fn run_check(dir: &Path, out: &mut dyn Write) -> Result<(), Failure> {
    let spec = spec::load(dir)?;
    let mut diagnostics = Vec::new();
    let mut coverage = Vec::new();
    for context in spec.contexts.values() {
        for profile in spec.profiles.values() {
            match plan::plan(&spec, &[context], profile) {
                Ok(plan) => coverage.push(covered(&spec, context, profile, &plan)?),
                Err(found) => diagnostics.extend(found),
            }
        }
    }
    if !diagnostics.is_empty() {
        return Err(Failure::Diagnostics(diagnostic::sorted(diagnostics)));
    }
    writeln!(out, "{}: {}", dir.display(), summary(&spec))?;
    for line in coverage {
        writeln!(out, "{line}")?;
    }
    Ok(())
}

fn run_profiles(dir: &Path, out: &mut dyn Write) -> Result<(), Failure> {
    for id in spec::load(dir)?.profiles.keys() {
        writeln!(out, "{id}")?;
    }
    Ok(())
}

fn covered(
    spec: &Spec,
    context: &Context,
    profile: &Profile,
    plan: &Plan,
) -> Result<String, Failure> {
    let expected: BTreeSet<_> = plan::kept_transitions(spec, context, profile)
        .map(|t| &t.key)
        .collect();
    let walked: BTreeSet<_> = plan
        .paths
        .iter()
        .flat_map(|path| &path.steps)
        .map(|step| &step.edge)
        .collect();
    let missing: Vec<String> = expected
        .difference(&walked)
        .map(ToString::to_string)
        .collect();
    if !missing.is_empty() {
        return Err(Failure::Message(format!(
            "the plan for {} on {} misses {}",
            context.id,
            profile.id,
            missing.join(", ")
        )));
    }
    let cover = if plan.paths.len() == 1 {
        "covers"
    } else {
        "cover"
    };
    Ok(format!(
        "{} on {}: {} {cover} {} of {}",
        context.id,
        profile.id,
        count(plan.paths.len(), "path"),
        expected.len(),
        count(expected.len(), "transition")
    ))
}

fn summary(spec: &Spec) -> String {
    let states = spec.contexts.values().map(|c| c.states.len()).sum();
    let transitions = spec.contexts.values().map(|c| c.transitions.len()).sum();
    let conditional = spec
        .contexts
        .values()
        .map(|c| {
            let states = c
                .states
                .values()
                .filter(|s| !s.condition.is_unconditional())
                .count();
            states
                + c.transitions
                    .iter()
                    .filter(|t| !t.condition.is_unconditional())
                    .count()
        })
        .sum();
    [
        count(spec.contexts.len(), "context"),
        count(states, "state"),
        count(transitions, "transition"),
        count(conditional, "conditional part"),
        count(spec.profiles.len(), "profile"),
    ]
    .join(", ")
}

fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

fn plan_arguments(args: &[String]) -> Option<(&str, Option<&str>, &str)> {
    let (mut dir, mut context, mut profile) = (None, None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--context" => context = Some(args.next()?.as_str()),
            "--profile" => profile = Some(args.next()?.as_str()),
            positional if dir.is_none() && !positional.starts_with('-') => dir = Some(positional),
            _ => return None,
        }
    }
    Some((dir?, context, profile?))
}

fn run_plan(
    dir: &Path,
    context: Option<&str>,
    profile: &str,
    out: &mut dyn Write,
) -> Result<(), Failure> {
    let spec = spec::load(dir)?;
    let known_contexts = || {
        spec.contexts
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let known_profiles = || {
        spec.profiles
            .keys()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let contexts: Vec<&Context> = match context {
        None => spec.contexts.values().collect(),
        Some(context) => vec![
            spec.contexts
                .values()
                .find(|c| c.id.as_str() == context)
                .ok_or_else(|| {
                    Failure::Message(format!(
                        "no context {context}; the flows declare {}",
                        known_contexts()
                    ))
                })?,
        ],
    };
    let profile = spec
        .profiles
        .values()
        .find(|p| p.id.as_str() == profile)
        .ok_or_else(|| {
            Failure::Message(format!(
                "no profile {profile}; the flows declare {}",
                known_profiles()
            ))
        })?;
    let plan = plan::plan(&spec, &contexts, profile)?;
    out.write_all(&plan::render(&plan).map_err(io::Error::from)?)?;
    Ok(())
}
