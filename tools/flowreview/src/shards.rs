use flowreview::model::{ProfileId, Spec};
use flowreview::plan::{self, Plan};
use flowreview::sha256::hex_digest;
use flowreview::spec;
use flowreview::trace::{PathTrace, Trace};
use serde::Deserialize;
use serde::de::IgnoredAny;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::Write;
use std::iter;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

// The CI capture budget is 25 minutes per runner. See docs/design.md
// for the arrival and setup estimates behind this limit.
const ARRIVAL_CAP: usize = 60;

#[derive(Deserialize)]
struct PathWeight {
    id: String,
    steps: Vec<IgnoredAny>,
}

#[derive(Deserialize)]
struct PlanPaths {
    paths: Vec<PathWeight>,
}

fn split(steps: impl Iterator<Item = usize>, count: NonZeroUsize) -> Vec<(usize, Vec<usize>)> {
    let arrivals: Vec<_> = steps.map(|steps| steps + 1).collect();
    let mut paths: Vec<_> = (0..arrivals.len()).collect();
    paths.sort_by_key(|&path| Reverse(arrivals[path]));
    let mut shards = vec![(0, Vec::new()); count.get()];
    for path in paths {
        if let Some((total, indices)) = shards.iter_mut().min_by_key(|(total, _)| *total) {
            *total += arrivals[path];
            indices.push(path);
        }
    }
    for (_, indices) in &mut shards {
        indices.sort_unstable();
    }
    shards
}

pub fn select(args: &[String], out: &mut dyn Write) -> Result<(), Box<dyn Error>> {
    let [file, index, count] = args else {
        return Err("usage: flowreview shard <plan.json> <index> <count>".into());
    };
    let index: NonZeroUsize = index.parse()?;
    let count: NonZeroUsize = count.parse()?;
    if index > count {
        return Err(format!("shard {index} is outside 1/{count} through {count}/{count}").into());
    }
    let plan: PlanPaths = serde_json::from_slice(&fs::read(file)?)?;
    let shards = split(plan.paths.iter().map(|path| path.steps.len()), count);
    let ids: Vec<_> = shards[index.get() - 1]
        .1
        .iter()
        .map(|&path| &plan.paths[path].id)
        .collect();
    serde_json::to_writer(&mut *out, &ids)?;
    writeln!(out)?;
    Ok(())
}

fn full_plan(spec: &Spec, profile: &str) -> Result<Plan, Box<dyn Error>> {
    let profile = spec
        .profiles
        .values()
        .find(|p| p.id.as_str() == profile)
        .ok_or_else(|| format!("unknown Flow profile {profile}"))?;
    let contexts: Vec<_> = spec.contexts.values().collect();
    Ok(plan::plan(spec, &contexts, profile).map_err(diagnostics)?)
}

fn diagnostics(found: Vec<flowreview::diagnostic::Diagnostic>) -> String {
    found
        .into_iter()
        .map(|diagnostic| diagnostic.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn check(args: &[String], out: &mut dyn Write) -> Result<(), Box<dyn Error>> {
    let [flows, config] = args else {
        return Err("usage: flowreview check-shards <flows> <counts.json>".into());
    };
    let spec = spec::load(Path::new(flows)).map_err(diagnostics)?;
    let counts: BTreeMap<String, NonZeroUsize> = serde_json::from_slice(&fs::read(config)?)?;
    if !counts
        .keys()
        .map(String::as_str)
        .eq(spec.profiles.keys().map(ProfileId::as_str))
    {
        return Err(format!("{config} must declare a shard count for every Flow profile").into());
    }
    for (profile, count) in counts {
        let plan = full_plan(&spec, &profile)?;
        let shards = split(plan.paths.iter().map(|path| path.steps.len()), count);
        for (index, (total, _)) in shards.into_iter().enumerate() {
            let index = index + 1;
            if total > ARRIVAL_CAP {
                return Err(format!(
                    "Flow {profile} {index}/{count} has {total} planned arrivals (cap {ARRIVAL_CAP}). Add a shard."
                ).into());
            }
            writeln!(
                out,
                "Flow {profile} {index}/{count}: {total} planned arrivals"
            )?;
        }
    }
    Ok(())
}

pub fn merge(args: &[String]) -> Result<(), Box<dyn Error>> {
    let usage = "usage: flowreview merge <flows> <profile> <out> <shard-dir>... (in shard order)";
    let [flows, profile, out, shards @ ..] = args else {
        return Err(usage.into());
    };
    let count = NonZeroUsize::new(shards.len()).ok_or(usage)?;
    let spec = spec::load(Path::new(flows)).map_err(diagnostics)?;
    let plan = full_plan(&spec, profile)?;
    let assignments = split(plan.paths.iter().map(|path| path.steps.len()), count);
    let digest = hex_digest(&plan::render(&plan)?);
    let mut provenance = None;
    let mut paths = BTreeMap::new();
    let mut evidence = BTreeMap::new();
    for (index, (shard, (_, indices))) in shards.iter().zip(assignments).enumerate() {
        let shard = Path::new(shard);
        let file = shard.join("trace.json");
        let bytes = fs::read(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        let trace: Trace = serde_json::from_slice(&bytes)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        if trace.version != 1 || trace.plan_digest != digest {
            return Err(format!(
                "{}: expected version 1 and plan digest {digest}",
                file.display()
            )
            .into());
        }
        if trace.provenance.profile != plan.profile.id
            || trace.provenance.toolchain != plan.toolchain
            || provenance
                .as_ref()
                .is_some_and(|first| first != &trace.provenance)
        {
            return Err(format!("{}: inconsistent shard provenance", file.display()).into());
        }
        provenance = Some(trace.provenance);
        let expected: Vec<_> = indices.iter().map(|&i| &plan.paths[i].id).collect();
        let recorded: Vec<_> = trace.paths.iter().map(|path| &path.id).collect();
        if expected != recorded {
            let missing: Vec<_> = expected
                .iter()
                .filter(|id| !recorded.contains(id))
                .collect();
            let unexpected: Vec<_> = recorded
                .iter()
                .filter(|id| !expected.contains(id))
                .collect();
            return Err(format!(
                "Flow {profile} shard {}/{count}: expected paths {expected:?}, recorded {recorded:?}. Missing paths {missing:?}, unexpected paths {unexpected:?}",
                index + 1,
            )
            .into());
        }
        collect_evidence(shard, &trace.paths, &mut evidence)?;
        paths.extend(indices.into_iter().zip(trace.paths));
    }
    let trace = Trace {
        version: 1,
        plan_digest: digest,
        provenance: provenance.ok_or("missing shard provenance")?,
        paths: paths.into_values().collect(),
    };
    write_trace(Path::new(out), evidence, &trace)
}

fn collect_evidence(
    shard: &Path,
    paths: &[PathTrace],
    evidence: &mut BTreeMap<PathBuf, PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let root = shard.canonicalize()?;
    let mut record = |file: &str| -> Result<(), Box<dyn Error>> {
        let relative = Path::new(file);
        let source = root.join(relative);
        if relative.file_name().is_none()
            || ![Path::new("shots"), Path::new("trees")]
                .iter()
                .any(|folder| relative.parent() == Some(*folder))
        {
            return Err(format!("invalid evidence path {}", source.display()).into());
        }
        let resolved = source
            .canonicalize()
            .map_err(|error| format!("{}: {error}", shard.join(relative).display()))?;
        if resolved != source || !resolved.is_file() {
            return Err(format!("invalid evidence {}", source.display()).into());
        }
        if let Some(previous) = evidence.insert(relative.to_owned(), resolved)
            && previous != source
        {
            return Err(format!("duplicate evidence {}", source.display()).into());
        }
        Ok(())
    };
    for path in paths {
        for arrival in iter::once(&path.launch).chain(path.steps.iter().map(|step| &step.arrival)) {
            if let Some(snapshot) = &arrival.snapshot {
                record(&snapshot.shot)?;
                record(&snapshot.tree)?;
            }
            if let Some(tree) = &arrival.forbidden_tree {
                record(tree)?;
            }
        }
        for tree in path.steps.iter().flat_map(|step| step.wait_trees.values()) {
            record(tree)?;
        }
    }
    Ok(())
}

fn write_trace(
    out: &Path,
    evidence: BTreeMap<PathBuf, PathBuf>,
    trace: &Trace,
) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = out.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(out)?;
    for folder in ["shots", "trees"] {
        fs::create_dir(out.join(folder))?;
    }
    for (relative, source) in evidence {
        fs::copy(source, out.join(relative))?;
    }
    let pending = out.join("trace.tmp");
    fs::write(&pending, serde_json::to_vec_pretty(trace)?)?;
    fs::rename(pending, out.join("trace.json"))?;
    Ok(())
}
