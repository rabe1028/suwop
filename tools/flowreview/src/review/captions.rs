use super::{Review, StateReview, Status};
use crate::caption::{self, Caption, CaptionRequest, cache_key, caption_pair, publish};
use serde::Serialize;
use serde_json::Value;
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub const DEFAULT_AGENT: &str = "npx -y @agentclientprotocol/claude-agent-acp@0.116.0";
pub const DEFAULT_AGENT_META: &str = r#"{"claudeCode":{"options":{"tools":[]}}}"#;

#[derive(Debug, Serialize)]
pub(super) struct CachedCaption {
    caption: Caption,
    agent: String,
    created_seconds: u64,
}

fn request(review: &Review, state: &StateReview) -> io::Result<CaptionRequest> {
    let d = &state.difference;
    let base = d.base.and_then(|i| review.base.checks[i].capture.as_ref());
    let head = d.head.map(|i| &review.head.checks[i]);
    let (Some(before), Some(after)) = (base, head.and_then(|c| c.capture.as_ref())) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "changed screen has no screenshot pair",
        ));
    };
    let transition = head
        .and_then(|c| c.edge.as_ref())
        .map_or_else(|| "Launch".into(), ToString::to_string);
    let context = format!(
        "Screen: {} ({})\nArrival: {}\nTree changes: {}",
        state.title,
        state.id,
        transition,
        serde_json::to_string(&d.changes)?
    );
    Ok(CaptionRequest {
        context,
        base_png: before.png()?,
        head_png: after.png()?,
    })
}

fn agent_record(cache: &Path, req: &CaptionRequest) -> PathBuf {
    cache
        .join("agents")
        .join(format!("{}.json", cache_key(&[], req)))
}

pub fn caption_changed(
    review: &Review,
    cache: &Path,
    command: &[String],
    meta: Option<&Value>,
) -> Result<(), Box<dyn Error>> {
    for state in review
        .states
        .iter()
        .filter(|s| s.difference.status == Status::Changed)
    {
        let req = request(review, state)?;
        caption_pair(&req, command, meta, Some(cache), Duration::from_secs(120))?;
        publish(
            &cache.join("agents"),
            &agent_record(cache, &req),
            &serde_json::to_vec(command)?,
        )?;
    }
    Ok(())
}

pub(super) fn cached(
    review: &Review,
    state: &StateReview,
    cache: &Path,
) -> Result<Option<CachedCaption>, Box<dyn Error>> {
    let req = request(review, state)?;
    let command: Vec<String> = match fs::read(agent_record(cache, &req)) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => DEFAULT_AGENT
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        Err(e) => return Err(e.into()),
    };
    let path = cache.join(format!("{}.json", cache_key(&command, &req)));
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some(CachedCaption {
        caption: caption::parse_caption(&text)?,
        agent: command.join(" "),
        created_seconds: fs::metadata(path)?
            .modified()?
            .duration_since(UNIX_EPOCH)?
            .as_secs(),
    }))
}
