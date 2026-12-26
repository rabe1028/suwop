use super::{Review, StateReview, Status};
use crate::caption::{
    self, AgentRecord, Caption, CaptionRequest, agent_record_path, cache_key, caption_pair,
};
use serde::Serialize;
use serde_json::Value;
use std::error::Error;
use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

pub const DEFAULT_AGENT: &str = "npx -y @agentclientprotocol/claude-agent-acp@0.116.0";
pub const DEFAULT_AGENT_META: &str =
    r#"{"claudeCode":{"options":{"tools":[],"settingSources":[]}}}"#;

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

pub(super) fn has_changed_pair(state: &StateReview) -> bool {
    let d = &state.difference;
    d.status == Status::Changed && d.paired && d.changed > 0
}

pub fn caption_changed(
    review: &Review,
    cache: &Path,
    command: &[String],
    meta: Option<&Value>,
) -> Result<(), Box<dyn Error>> {
    for state in review.states.iter().filter(|s| has_changed_pair(s)) {
        let req = request(review, state)?;
        caption_pair(&req, command, meta, Some(cache), Duration::from_secs(120))?;
    }
    Ok(())
}

pub(super) fn cached(
    review: &Review,
    state: &StateReview,
    cache: &Path,
) -> Result<Option<CachedCaption>, Box<dyn Error>> {
    let req = request(review, state)?;
    let agent: AgentRecord = match fs::read(agent_record_path(cache, &req)) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => AgentRecord {
            command: DEFAULT_AGENT
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
            meta: Some(serde_json::from_str(DEFAULT_AGENT_META)?),
        },
        Err(e) => return Err(e.into()),
    };
    let path = cache.join(format!(
        "{}.json",
        cache_key(&agent.command, agent.meta.as_ref(), &req)
    ));
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some(CachedCaption {
        caption: caption::parse_caption(&text)?,
        agent: agent.command.join(" "),
        created_seconds: fs::metadata(path)?
            .modified()?
            .duration_since(UNIX_EPOCH)?
            .as_secs(),
    }))
}
