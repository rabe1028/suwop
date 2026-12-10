mod wire;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::error::Error;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};
use wire::{
    Body, Content, Id, Initialized, Message, Method, Notification, PromptResult, Session, Update,
};

#[derive(Debug)]
pub enum AcpError {
    Io(io::Error),
    Json(serde_json::Error),
    Protocol(String),
    Rpc { code: i64, message: String },
    MissingImageCapability,
    Stopped(String),
    Timeout,
    Disconnected,
}

impl fmt::Display for AcpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "agent I/O: {error}"),
            Self::Json(error) => write!(f, "agent JSON: {error}"),
            Self::Protocol(message) => f.write_str(message),
            Self::Rpc { code, message } => write!(f, "agent error {code}: {message}"),
            Self::MissingImageCapability => f.write_str("agent does not support image prompts"),
            Self::Stopped(reason) => write!(f, "agent stopped with {reason}"),
            Self::Timeout => f.write_str("agent request timed out"),
            Self::Disconnected => f.write_str("agent connection closed"),
        }
    }
}

impl Error for AcpError {}

impl From<io::Error> for AcpError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for AcpError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Image {
        #[serde(rename = "mimeType")]
        mime_type: String,
        data: String,
    },
}

impl ContentBlock {
    #[must_use]
    pub fn png(bytes: &[u8]) -> Self {
        Self::Image {
            mime_type: "image/png".into(),
            data: encode_base64(bytes),
        }
    }
}

#[must_use]
pub fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or_default();
        let c = chunk.get(2).copied().unwrap_or_default();
        let digit = |index: u8| char::from(ALPHABET[usize::from(index)]);
        output.push(digit(a >> 2));
        output.push(digit((a & 3) << 4 | b >> 4));
        output.push(if chunk.len() >= 2 {
            digit((b & 15) << 2 | c >> 6)
        } else {
            '='
        });
        output.push(if chunk.len() == 3 { digit(c & 63) } else { '=' });
    }
    output
}

#[derive(Debug)]
pub struct PromptReply {
    pub text: String,
    pub stop_reason: String,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Frame {
    Request {
        jsonrpc: &'static str,
        id: u64,
        method: &'static str,
        params: Value,
    },
    Reply(Value),
}

#[derive(Debug)]
struct Outgoing {
    message: Frame,
    written: Sender<Result<(), AcpError>>,
}

fn enqueue(
    sender: &Sender<Outgoing>,
    message: Frame,
) -> Result<Receiver<Result<(), AcpError>>, AcpError> {
    let (written, ack) = mpsc::channel();
    sender
        .send(Outgoing { message, written })
        .map_err(|_| AcpError::Disconnected)?;
    Ok(ack)
}

#[derive(Debug)]
enum Event {
    Chunk {
        session: String,
        text: String,
    },
    Response {
        id: Id,
        result: Result<Value, AcpError>,
    },
}

fn read_event(line: &str, sender: &Weak<Sender<Outgoing>>) -> Result<Option<Event>, AcpError> {
    let message: Message = serde_json::from_str(line)?;
    match message.body {
        Body::Call {
            id: Some(id),
            method,
            params,
        } => {
            let reply = wire::answer(&id, &method, params);
            let sender = sender.upgrade().ok_or(AcpError::Disconnected)?;
            enqueue(&sender, Frame::Reply(reply))?
                .recv()
                .map_err(|_| AcpError::Disconnected)??;
            Ok(None)
        }
        Body::Call {
            id: None,
            method: Method::Update,
            params,
        } => {
            let notification: Notification = serde_json::from_value(params)?;
            if let Update::AgentMessageChunk {
                content: Content::Text { text },
            } = notification.update
            {
                Ok(Some(Event::Chunk {
                    session: notification.session_id,
                    text,
                }))
            } else {
                Ok(None)
            }
        }
        Body::Call { .. } => Ok(None),
        Body::Result { id, result } => Ok(Some(Event::Response {
            id,
            result: Ok(result),
        })),
        Body::Error { id, error } => Ok(Some(Event::Response {
            id,
            result: Err(AcpError::Rpc {
                code: error.code,
                message: error.message,
            }),
        })),
    }
}

#[derive(Debug)]
pub struct Connection {
    incoming: Receiver<Result<Event, AcpError>>,
    outgoing: Arc<Sender<Outgoing>>,
    next_id: Option<u64>,
    child: Option<Child>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Deadline {
    start: Instant,
    timeout: Duration,
}

impl Deadline {
    fn receive<T>(&self, receiver: &Receiver<T>) -> Result<T, AcpError> {
        let remaining = self
            .timeout
            .checked_sub(self.start.elapsed())
            .ok_or(AcpError::Timeout)?;
        receiver
            .recv_timeout(remaining)
            .map_err(|error| match error {
                RecvTimeoutError::Timeout => AcpError::Timeout,
                RecvTimeoutError::Disconnected => AcpError::Disconnected,
            })
    }
}

impl Connection {
    pub fn new(reader: impl Read + Send + 'static, writer: impl Write + Send + 'static) -> Self {
        let (incoming_tx, incoming) = mpsc::sync_channel(1);
        let (outgoing, outgoing_rx) = mpsc::channel::<Outgoing>();
        let outgoing = Arc::new(outgoing);
        let replies = Arc::downgrade(&outgoing);
        thread::spawn(move || {
            for line in BufReader::new(reader).lines() {
                let parsed = line
                    .map_err(AcpError::Io)
                    .and_then(|line| read_event(&line, &replies))
                    .transpose();
                let Some(parsed) = parsed else { continue };
                let failed = parsed.is_err();
                if incoming_tx.send(parsed).is_err() || failed {
                    break;
                }
            }
        });
        // A full stdin pipe can block even before the agent has received the prompt.
        thread::spawn(move || {
            let mut writer = io::BufWriter::new(writer);
            for packet in outgoing_rx {
                let written = (|| {
                    serde_json::to_writer(&mut writer, &packet.message)?;
                    writer.write_all(b"\n")?;
                    writer.flush()?;
                    Ok(())
                })();
                let failed = written.is_err();
                if packet.written.send(written).is_err() || failed {
                    break;
                }
            }
        });
        Self {
            incoming,
            outgoing,
            next_id: Some(1),
            child: None,
        }
    }

    fn request<T: DeserializeOwned>(
        &mut self,
        method: &'static str,
        params: Value,
        timeout: Duration,
        mut chunk: impl FnMut(&str, &str),
    ) -> Result<T, AcpError> {
        let deadline = Deadline {
            start: Instant::now(),
            timeout,
        };
        let number = self.next_id.take().ok_or(AcpError::Disconnected)?;
        let ack = enqueue(
            &self.outgoing,
            Frame::Request {
                jsonrpc: "2.0",
                id: number,
                method,
                params,
            },
        )?;
        deadline.receive(&ack)??;
        let id = Id::Number(number.into());
        loop {
            match deadline.receive(&self.incoming)?? {
                Event::Chunk { session, text } => chunk(&session, &text),
                Event::Response { id: reply, result } if reply == id => {
                    self.next_id = number.checked_add(1);
                    return Ok(serde_json::from_value(result?)?);
                }
                Event::Response { .. } => (),
            }
        }
    }

    pub fn initialize(&mut self, timeout: Duration) -> Result<(), AcpError> {
        let reply: Initialized = self.request(
            "initialize",
            json!({"protocolVersion":1, "clientCapabilities":{}}),
            timeout,
            |_, _| (),
        )?;
        if reply.protocol_version != 1 {
            return Err(AcpError::Protocol(format!(
                "unsupported ACP version {}",
                reply.protocol_version
            )));
        }
        if !reply.agent_capabilities.prompt_capabilities.image {
            return Err(AcpError::MissingImageCapability);
        }
        Ok(())
    }

    pub fn new_session(
        &mut self,
        cwd: &Path,
        meta: Option<&Value>,
        timeout: Duration,
    ) -> Result<String, AcpError> {
        if !cwd.is_absolute() {
            return Err(AcpError::Protocol("session cwd must be absolute".into()));
        }
        let mut params = json!({"cwd":cwd.to_str().ok_or_else(|| AcpError::Protocol("session cwd must be UTF-8".into()))?, "mcpServers":[]});
        if let Some(meta) = meta {
            params["_meta"] = meta.clone();
        }
        let reply: Session = self.request("session/new", params, timeout, |_, _| ())?;
        Ok(reply.session_id)
    }

    pub fn prompt(
        &mut self,
        session: &str,
        prompt: &[ContentBlock],
        timeout: Duration,
    ) -> Result<PromptReply, AcpError> {
        let mut text = String::new();
        let reply: PromptResult = self.request(
            "session/prompt",
            json!({"sessionId":session, "prompt":prompt}),
            timeout,
            |source, chunk| {
                if source == session {
                    text.push_str(chunk);
                }
            },
        )?;
        if reply.stop_reason != "end_turn" {
            return Err(AcpError::Stopped(reply.stop_reason));
        }
        Ok(PromptReply {
            text,
            stop_reason: reply.stop_reason,
        })
    }
}

pub fn spawn(command: &[String]) -> Result<Connection, AcpError> {
    let (program, args) = command
        .split_first()
        .ok_or_else(|| AcpError::Protocol("empty agent command".into()))?;
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let reader = child.stdout.take().ok_or(AcpError::Disconnected)?;
    let writer = child.stdin.take().ok_or(AcpError::Disconnected)?;
    let mut client = Connection::new(reader, writer);
    client.child = Some(child);
    Ok(client)
}
