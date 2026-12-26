use flowreview::review::{
    DEFAULT_AGENT, DEFAULT_AGENT_META, PAGE_LIMIT, Pages, caption_changed, compare_profiles,
    write_page,
};
use flowreview::{model::Spec, spec};
use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

fn load(dir: &str) -> Result<Spec, String> {
    spec::load(Path::new(dir)).map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    })
}

pub(crate) fn run(command: &str, args: &[String]) -> Result<(), Box<dyn Error>> {
    let (flows, args) = args.split_first().ok_or("missing flow directory")?;
    let specific: &[&str] = if command == "review" {
        &["--out", "--base-flows", "--captions", "--pages"]
    } else {
        &["--cache", "--agent", "--agent-meta"]
    };
    let mut options = BTreeMap::new();
    let (mut base, mut head) = (Vec::new(), Vec::new());
    for pair in args.chunks(2) {
        let [key, value] = pair else {
            return Err(format!("missing value for {}", pair[0]).into());
        };
        match key.as_str() {
            "--base" => base.push(Path::new(value)),
            "--head" => head.push(Path::new(value)),
            key if specific.contains(&key) => {
                if options.insert(key, value.as_str()).is_some() {
                    return Err(format!("duplicate option {key}").into());
                }
            }
            _ => return Err(format!("unknown {command} option {key}").into()),
        }
    }
    let required = |key| {
        options
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key}"))
    };
    let target = Path::new(required(if command == "review" {
        "--out"
    } else {
        "--cache"
    })?);
    if base.is_empty() && head.is_empty() {
        return Err("missing --base and --head".into());
    }
    let spec = load(flows)?;
    let base_flows = options
        .get("--base-flows")
        .map(|dir| load(dir))
        .transpose()?;
    let reviews = compare_profiles(&spec, &base, &head, base_flows.as_ref())?;
    if command == "review" {
        write_page(
            &reviews,
            target,
            options.get("--captions").map(Path::new),
            options.get("--pages").map(|dir| Pages {
                dir: Path::new(dir),
                limit: PAGE_LIMIT,
            }),
        )
    } else {
        let (agent, default_meta) = match options.get("--agent") {
            Some(agent) => (*agent, None),
            None => (DEFAULT_AGENT, Some(DEFAULT_AGENT_META)),
        };
        let agent = agent
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        if agent.is_empty() {
            return Err("empty agent command".into());
        }
        let meta = options
            .get("--agent-meta")
            .copied()
            .or(default_meta)
            .map(serde_json::from_str)
            .transpose()?;
        for review in &reviews {
            caption_changed(review, target, &agent, meta.as_ref())?;
        }
        Ok(())
    }
}
