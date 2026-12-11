#![allow(clippy::unwrap_used)]

use flowreview::acp::{AcpError, Connection, ContentBlock, encode_base64};
use flowreview::caption::{CaptionError, CaptionRequest, Impact, caption_in_session};
use serde_json::{Value, json};
use std::io::{self, BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(3);
const ANSWER: &str = r#"{"summary":"Title changed","changes":[],"impact":"content"}"#;

struct Peer {
    input: BufReader<PipeReader>,
    output: PipeWriter,
}

impl Peer {
    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.input.read_line(&mut line).unwrap();
        let message: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(message["jsonrpc"], "2.0");
        message
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.output, "{message}").unwrap();
    }

    fn result(&mut self, id: &Value, result: &Value) {
        self.send(&json!({"jsonrpc":"2.0","id":id,"result":result}));
    }

    fn request(&mut self, method: &str) -> Value {
        let message = self.receive();
        assert_eq!(message["method"], method);
        message
    }

    fn chunk(&mut self, text: &str) {
        self.send(&json!({"jsonrpc":"2.0","method":"session/update","params":{
            "sessionId":"session-1", "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}
        }}));
    }

    fn end(&mut self, id: &Value) {
        self.result(id, &json!({"stopReason":"end_turn"}));
    }
}

fn connect(script: impl FnOnce(&mut Peer) + Send + 'static) -> (Connection, JoinHandle<()>) {
    let (reader, output) = io::pipe().unwrap();
    let (input, writer) = io::pipe().unwrap();
    let task = thread::spawn(move || {
        script(&mut Peer {
            input: BufReader::new(input),
            output,
        });
    });
    (Connection::new(reader, writer), task)
}

#[test]
fn rfc4648_vectors() {
    for (input, expected) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(encode_base64(input.as_bytes()), expected);
    }
    assert_eq!(encode_base64(&[0xfb, 0xff, 0xff]), "+///");
}

#[test]
fn negotiates_rejects_permission_and_streams_text() {
    let cwd = std::env::temp_dir().join(format!("flowreview-session-test-{}", std::process::id()));
    std::fs::create_dir(&cwd).unwrap();
    let expected_cwd = cwd.clone();
    let meta = json!({"claudeCode":{"options":{"tools":[]}}});
    let expected_meta = meta.clone();
    let (mut client, fake) = connect(move |peer| {
        let init = peer.request("initialize");
        assert_eq!(
            init["params"],
            json!({"protocolVersion":1,"clientCapabilities":{}})
        );
        peer.result(
            &init["id"],
            &json!({"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":true}}}),
        );
        let session = peer.request("session/new");
        assert_eq!(
            session["params"],
            json!({"cwd":expected_cwd,"mcpServers":[],"_meta":expected_meta})
        );
        assert_eq!(std::fs::read_dir(expected_cwd).unwrap().count(), 0);
        peer.result(&session["id"], &json!({"sessionId":"session-1"}));
        let prompt = peer.request("session/prompt");
        assert_eq!(
            prompt["params"],
            json!({"sessionId":"session-1", "prompt":[
                {"type":"text","text":"compare"},
                {"type":"image","mimeType":"image/png","data":"YmFzZQ=="},
                {"type":"image","mimeType":"image/png","data":"aGVhZA=="}
            ]})
        );
        peer.send(&json!({"jsonrpc":"2.0","id":"perm","method":"session/request_permission","params":{"options":[
            {"kind":"allow_once","optionId":"allow"}, {"kind":"reject_always","optionId":"never"}, {"kind":"reject_once","optionId":"reject"}]}}));
        assert_eq!(
            peer.receive(),
            json!({"jsonrpc":"2.0","id":"perm","result":{"outcome":{"outcome":"selected","optionId":"reject"}}})
        );
        peer.chunk("Title ");
        peer.send(&json!({"jsonrpc":"2.0","method":"private/notification"}));
        peer.send(&json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"wrong session"}}}}));
        peer.send(&json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"session-1","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"thought"}}}}));
        peer.send(&json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"session-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"image","data":"AA=="}}}}));
        peer.end(&json!(111));
        peer.chunk("changed");
        peer.end(&prompt["id"]);
    });
    client.initialize(LIMIT).unwrap();
    let session = client.new_session(&cwd, Some(&meta), LIMIT).unwrap();
    let reply = client
        .prompt(
            &session,
            &[
                ContentBlock::Text {
                    text: "compare".into(),
                },
                ContentBlock::png(b"base"),
                ContentBlock::png(b"head"),
            ],
            LIMIT,
        )
        .unwrap();
    assert_eq!(reply.text, "Title changed");
    assert_eq!(reply.stop_reason, "end_turn");
    fake.join().unwrap();
    std::fs::remove_dir(cwd).unwrap();
}

#[test]
fn replies_to_agent_requests_while_idle() {
    let (done, received) = std::sync::mpsc::channel();
    let (_client, fake) = connect(move |peer| {
        for (options, outcome) in [
            (
                json!([{"optionId":"deny","kind":"reject_always"}]),
                json!({"outcome":"selected","optionId":"deny"}),
            ),
            (
                json!([{"optionId":"yes","kind":"allow_once"}]),
                json!({"outcome":"cancelled"}),
            ),
        ] {
            peer.send(&json!({"jsonrpc":"2.0","id":1,"method":"session/request_permission","params":{"options":options}}));
            assert_eq!(
                peer.receive(),
                json!({"jsonrpc":"2.0","id":1,"result":{"outcome":outcome}})
            );
        }
        peer.send(
            &json!({"jsonrpc":"2.0","id":"unknown","method":"fs/read_text_file","params":{}}),
        );
        let error = peer.receive();
        assert_eq!(error["id"], "unknown");
        assert_eq!(error["error"]["code"], -32601);
        done.send(()).unwrap();
    });
    received.recv_timeout(LIMIT).unwrap();
    fake.join().unwrap();
}

#[test]
fn requires_advertised_image_support() {
    for capabilities in [json!({}), json!({"promptCapabilities":{"image":false}})] {
        let (mut client, fake) = connect(move |peer| {
            let init = peer.request("initialize");
            peer.result(
                &init["id"],
                &json!({"protocolVersion":1, "agentCapabilities":capabilities}),
            );
        });
        assert!(matches!(
            client.initialize(LIMIT),
            Err(AcpError::MissingImageCapability)
        ));
        fake.join().unwrap();
    }
}

#[test]
fn rejects_non_end_turn() {
    let (mut client, fake) = connect(|peer| {
        let prompt = peer.request("session/prompt");
        peer.chunk(ANSWER);
        peer.result(&prompt["id"], &json!({"stopReason":"max_tokens"}));
    });
    assert!(
        matches!(client.prompt("session-1", &[], LIMIT), Err(AcpError::Stopped(reason)) if reason == "max_tokens")
    );
    fake.join().unwrap();
}

#[test]
fn silent_agent_times_out() {
    let (release, stop) = std::sync::mpsc::channel();
    let (mut client, fake) = connect(move |peer| {
        peer.request("initialize");
        stop.recv_timeout(LIMIT).unwrap();
    });
    assert!(matches!(
        client.initialize(Duration::from_millis(100)),
        Err(AcpError::Timeout)
    ));
    release.send(()).unwrap();
    fake.join().unwrap();
}

#[test]
fn blocked_prompt_write_times_out() {
    let (release, stop) = std::sync::mpsc::channel();
    let (mut client, fake) = connect(move |_| {
        stop.recv_timeout(LIMIT).unwrap();
    });
    let block = ContentBlock::Text {
        text: "x".repeat(2_000_000),
    };
    assert!(matches!(
        client.prompt("session-1", &[block], Duration::from_millis(100)),
        Err(AcpError::Timeout)
    ));
    release.send(()).unwrap();
    fake.join().unwrap();
}

fn retry(second_answer: &'static str) -> Result<flowreview::caption::Caption, CaptionError> {
    let request = CaptionRequest {
        context: "画面タイトルの変更".into(),
        base_png: vec![0],
        head_png: vec![1],
    };
    let (mut client, fake) = connect(move |peer| {
        let first = peer.request("session/prompt");
        let blocks = first["params"]["prompt"].as_array().unwrap();
        assert!(
            blocks[0]["text"]
                .as_str()
                .unwrap()
                .contains("画面タイトルの変更")
        );
        assert_eq!(
            blocks[1],
            json!({"type":"image","mimeType":"image/png","data":"AA=="})
        );
        assert_eq!(
            blocks[2],
            json!({"type":"image","mimeType":"image/png","data":"AQ=="})
        );
        peer.chunk(r#"{"changes":[],"impact":"none"}"#);
        peer.end(&first["id"]);
        let second = peer.request("session/prompt");
        assert_ne!(second["id"], first["id"]);
        assert_eq!(second["params"]["sessionId"], first["params"]["sessionId"]);
        let blocks = second["params"]["prompt"].as_array().unwrap();
        assert_eq!(blocks.len(), 1);
        assert!(
            blocks[0]["text"]
                .as_str()
                .unwrap()
                .contains("missing field `summary`")
        );
        peer.chunk(second_answer);
        peer.end(&second["id"]);
        let mut unexpected = String::new();
        assert_eq!(peer.input.read_line(&mut unexpected).unwrap(), 0);
    });
    let result = caption_in_session(&mut client, "session-1", &request, LIMIT);
    drop(client);
    fake.join().unwrap();
    result
}

#[test]
fn retries_parse_error_in_same_session() {
    assert_eq!(retry(ANSWER).unwrap().impact, Impact::Content);
}

#[test]
fn stops_after_second_parse_error() {
    assert!(matches!(
        retry("still invalid"),
        Err(CaptionError::Answer(_))
    ));
}
