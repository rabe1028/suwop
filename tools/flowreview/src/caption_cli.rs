use flowreview::caption::{CaptionRequest, caption_pair};
use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

pub(crate) fn run(args: &[String], out: &mut dyn Write) -> Result<(), Box<dyn Error>> {
    let mut args = args.iter().cloned();
    let mut options = BTreeMap::new();
    while let Some(flag) = args.next() {
        if !matches!(
            flag.as_str(),
            "--base"
                | "--head"
                | "--context"
                | "--agent"
                | "--agent-meta"
                | "--cache"
                | "--timeout-secs"
        ) {
            return Err(format!("unknown caption-pair option {flag}").into());
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        if options.insert(flag.clone(), value).is_some() {
            return Err(format!("duplicate option {flag}").into());
        }
    }
    let mut required = |flag: &str| {
        options
            .remove(flag)
            .ok_or_else(|| format!("missing {flag}"))
    };
    let base = required("--base")?;
    let head = required("--head")?;
    let context = required("--context")?;
    let command: Vec<_> = required("--agent")?
        .split_whitespace()
        .map(String::from)
        .collect();
    if command.is_empty() {
        return Err("empty agent command".into());
    }
    let meta = options
        .get("--agent-meta")
        .map(|value| serde_json::from_str(value))
        .transpose()?;
    let cache = options.get("--cache").map(Path::new);
    let seconds = options
        .get("--timeout-secs")
        .map(|value| value.parse::<u64>())
        .transpose()?
        .unwrap_or(120);
    let request = CaptionRequest {
        context,
        base_png: fs::read(base)?,
        head_png: fs::read(head)?,
    };
    let caption = caption_pair(
        &request,
        &command,
        meta.as_ref(),
        cache,
        Duration::from_secs(seconds),
    )?;
    serde_json::to_writer(&mut *out, &caption)?;
    writeln!(out)?;
    Ok(())
}
