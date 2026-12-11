use crate::acp::{self, AcpError, Connection, ContentBlock};
use crate::sha256::hex_digest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub const PROMPT_VERSION: &str = "flowreview-caption-v1";

#[derive(Debug)]
pub struct CaptionRequest {
    pub context: String,
    pub base_png: Vec<u8>,
    pub head_png: Vec<u8>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Caption {
    pub summary: String,
    pub changes: Vec<CaptionChange>,
    pub impact: Impact,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct CaptionChange {
    pub kind: String,
    pub element: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Impact {
    None,
    Cosmetic,
    Content,
    Behavior,
}

#[must_use]
pub fn build_prompt(request: &CaptionRequest) -> Vec<ContentBlock> {
    let text = format!(
        r#"Compare the BEFORE (first image) and AFTER (second image) screenshots of the same app screen.
Use the context below: the screen title, the transition that led there, and the deterministically measured accessibility-tree changes. Describe only visible differences. Never guess at causes.
Answer in the language of the context. Return one JSON object only, with a nonempty summary, a changes array, and an impact of "none", "cosmetic", "content", or "behavior".
Each change has a string kind and optional string fields element, before, and after. For identical screens use an empty changes array and "none".
Context:
{}"#,
        request.context
    );
    vec![
        ContentBlock::Text { text },
        ContentBlock::png(&request.base_png),
        ContentBlock::png(&request.head_png),
    ]
}

#[derive(Debug)]
pub enum ParseError {
    InvalidFence,
    ExpectedObject,
    Json(serde_json::Error),
    EmptySummary,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFence => f.write_str("expected a single fenced JSON object"),
            Self::ExpectedObject => f.write_str("expected a caption JSON object"),
            Self::Json(error) => write!(f, "invalid caption JSON: {error}"),
            Self::EmptySummary => f.write_str("caption summary must contain text"),
        }
    }
}

impl Error for ParseError {}

pub fn parse_caption(answer: &str) -> Result<Caption, ParseError> {
    let answer = answer.trim();
    let body = if answer.starts_with("```") || answer.starts_with("~~~") {
        let (opening, rest) = answer.split_once('\n').ok_or(ParseError::InvalidFence)?;
        let (body, closing) = rest.rsplit_once('\n').ok_or(ParseError::InvalidFence)?;
        let marker = opening.as_bytes()[0];
        let length = opening.bytes().take_while(|&byte| byte == marker).count();
        let closing = closing.trim();
        if closing.len() < length || !closing.bytes().all(|byte| byte == marker) {
            return Err(ParseError::InvalidFence);
        }
        body.trim()
    } else {
        answer
    };
    if !body.starts_with('{') {
        return Err(ParseError::ExpectedObject);
    }
    let caption: Caption = serde_json::from_str(body).map_err(ParseError::Json)?;
    if caption.summary.trim().is_empty() {
        return Err(ParseError::EmptySummary);
    }
    Ok(caption)
}

#[derive(Debug)]
pub enum CaptionError {
    Agent(AcpError),
    Answer(ParseError),
    Io(io::Error),
    CacheEncoding(serde_json::Error),
}

impl fmt::Display for CaptionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Agent(error) => error.fmt(f),
            Self::Answer(error) => error.fmt(f),
            Self::Io(error) => error.fmt(f),
            Self::CacheEncoding(error) => error.fmt(f),
        }
    }
}

impl Error for CaptionError {}

impl From<AcpError> for CaptionError {
    fn from(error: AcpError) -> Self {
        Self::Agent(error)
    }
}

impl From<io::Error> for CaptionError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn caption_in_session(
    client: &mut Connection,
    session: &str,
    request: &CaptionRequest,
    timeout: Duration,
) -> Result<Caption, CaptionError> {
    let first = client.prompt(session, &build_prompt(request), timeout)?;
    match parse_caption(&first.text) {
        Ok(caption) => Ok(caption),
        Err(error) => {
            let retry = ContentBlock::Text {
                text: format!(
                    "Your answer could not be parsed: {error}. Use the previous context and screenshots and reply again with one valid caption JSON object only."
                ),
            };
            let second = client.prompt(session, &[retry], timeout)?;
            parse_caption(&second.text).map_err(CaptionError::Answer)
        }
    }
}

#[must_use]
pub fn cache_key(command: &[String], meta: Option<&Value>, request: &CaptionRequest) -> String {
    fn append(bytes: &mut Vec<u8>, field: &[u8]) {
        bytes.extend_from_slice(&(field.len() as u64).to_be_bytes());
        bytes.extend_from_slice(field);
    }
    let mut input = Vec::new();
    append(&mut input, PROMPT_VERSION.as_bytes());
    input.extend_from_slice(&(command.len() as u64).to_be_bytes());
    for arg in command {
        append(&mut input, arg.as_bytes());
    }
    let meta = meta.map_or_else(String::new, Value::to_string);
    append(&mut input, meta.as_bytes());
    append(&mut input, &request.base_png);
    append(&mut input, &request.head_png);
    append(&mut input, request.context.as_bytes());
    hex_digest(&input)
}

struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    fn inside(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        loop {
            let name = format!(
                ".flowreview-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let path = parent.join(name);
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
        }
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn publish(dir: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let staging = TemporaryDirectory::inside(dir)?;
    let file = staging.0.join("data");
    fs::write(&file, bytes)?;
    fs::rename(file, path)
}

#[derive(Deserialize, Serialize)]
pub(crate) struct AgentRecord {
    pub command: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_meta"
    )]
    pub meta: Option<Value>,
}

fn present_meta<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

pub(crate) fn agent_record_path(cache: &Path, request: &CaptionRequest) -> PathBuf {
    cache
        .join("agents")
        .join(format!("{}.json", cache_key(&[], None, request)))
}

pub fn caption_pair(
    request: &CaptionRequest,
    command: &[String],
    meta: Option<&Value>,
    cache: Option<&Path>,
    timeout: Duration,
) -> Result<Caption, CaptionError> {
    let Some(dir) = cache else {
        return generate_caption(request, command, meta, timeout);
    };
    let path = dir.join(format!("{}.json", cache_key(command, meta, request)));
    let caption = match fs::read_to_string(&path) {
        Ok(hit) => parse_caption(&hit).map_err(CaptionError::Answer)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let caption = generate_caption(request, command, meta, timeout)?;
            publish(
                dir,
                &path,
                &serde_json::to_vec(&caption).map_err(CaptionError::CacheEncoding)?,
            )?;
            caption
        }
        Err(error) => return Err(error.into()),
    };
    let agent = AgentRecord {
        command: command.to_vec(),
        meta: meta.cloned(),
    };
    publish(
        &dir.join("agents"),
        &agent_record_path(dir, request),
        &serde_json::to_vec(&agent).map_err(CaptionError::CacheEncoding)?,
    )?;
    Ok(caption)
}

fn generate_caption(
    request: &CaptionRequest,
    command: &[String],
    meta: Option<&Value>,
    timeout: Duration,
) -> Result<Caption, CaptionError> {
    let cwd = TemporaryDirectory::inside(&std::path::absolute(std::env::temp_dir())?)?;
    let mut client = acp::spawn(command)?;
    client.initialize(timeout)?;
    let session = client.new_session(&cwd.0, meta, timeout)?;
    caption_in_session(&mut client, &session, request, timeout)
}
