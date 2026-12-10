#![allow(clippy::unwrap_used)]

use flowreview::caption::{CaptionRequest, Impact, cache_key, parse_caption};

const CAPTION: &str =
    r#"{"summary":"タイトルを変更","changes":[{"kind":"text","after":"写真"}],"impact":"content"}"#;

#[test]
fn parses_object_and_single_fence() {
    for answer in [
        CAPTION.into(),
        format!("  ```json\r\n{CAPTION}\r\n```  "),
        format!("```\n{CAPTION}\n```"),
        format!("~~~JSON\n{CAPTION}\n~~~"),
    ] {
        let caption = parse_caption(&answer).unwrap();
        assert_eq!(caption.summary, "タイトルを変更");
        assert_eq!(caption.impact, Impact::Content);
        assert_eq!(caption.changes[0].after.as_deref(), Some("写真"));
        assert_eq!(caption.changes[0].element, None);
        assert_eq!(caption.changes[0].before, None);
    }
}

#[test]
fn rejects_invalid_summary_and_impact() {
    for answer in [
        r#"{"changes":[],"impact":"none"}"#,
        r#"{"summary":"","changes":[],"impact":"none"}"#,
        r#"{"summary":"  ","changes":[],"impact":"none"}"#,
        r#"{"summary":"ok","changes":[],"impact":"major"}"#,
    ] {
        assert!(parse_caption(answer).is_err(), "{answer}");
    }
}

#[test]
fn rejects_arrays_prose_and_multiple_answers() {
    for answer in [
        r#"["summary", [], "none"]"#.into(),
        format!("intro\n{CAPTION}"),
        format!("{CAPTION}\n{CAPTION}"),
        format!("```json\n{CAPTION}\n```\noutro"),
        format!("```json\n{CAPTION}\n```\n```\n{CAPTION}\n```"),
    ] {
        assert!(parse_caption(&answer).is_err(), "{answer}");
    }
}

#[test]
fn cache_key_tracks_command_images_context_and_field_boundaries() {
    let key = |args: &[&str], base: &[u8], head: &[u8], context: &str| {
        let args: Vec<_> = args.iter().map(|arg| (*arg).to_owned()).collect();
        cache_key(
            &args,
            &CaptionRequest {
                base_png: base.into(),
                head_png: head.into(),
                context: context.into(),
            },
        )
    };
    let original = key(&["ab", "c"], b"xy", b"z", "ctx");
    assert_eq!(original.len(), 64);
    for altered in [
        key(&["a", "bc"], b"xy", b"z", "ctx"),
        key(&["ab", "c"], b"x", b"yz", "ctx"),
        key(&["ab", "c"], b"xy", b"q", "ctx"),
        key(&["ab", "c"], b"z", b"xy", "ctx"),
        key(&["ab", "c"], b"xy", b"z", "new"),
    ] {
        assert_ne!(altered, original);
    }
}

#[cfg(unix)]
#[test]
fn cli_cache_hit_skips_agent_process() {
    use std::fs;
    use std::process::Command;

    let temp = std::env::temp_dir().join(format!("flowreview-cli-test-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    fs::write(temp.join("agent.sh"), r#"set -eu
echo called >> calls
echo diagnostic >&2
read -r init
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":{"image":true}}}}'
read -r session
echo '{"jsonrpc":"2.0","id":2,"result":{"sessionId":"fixture"}}'
read -r prompt
echo '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"fixture","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"{\"summary\":\"CLI result\",\"changes\":[],\"impact\":\"none\"}"}}}}'
echo '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
"#).unwrap();
    fs::write(temp.join("base.png"), b"base bytes").unwrap();
    fs::write(temp.join("head.png"), b"head bytes").unwrap();
    let run = || {
        let output = Command::new(env!("CARGO_BIN_EXE_flowreview"))
            .current_dir(&temp)
            .args([
                "caption-pair",
                "--base",
                "base.png",
                "--head",
                "head.png",
                "--context",
                "title",
                "--agent",
                "sh agent.sh",
                "--agent-meta",
                r#"{"adapter":true}"#,
                "--cache",
                "cache",
                "--timeout-secs",
                "3",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{:?}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.stderr, b"");
        parse_caption(std::str::from_utf8(&output.stdout).unwrap()).unwrap()
    };
    let generated = run();
    assert_eq!(generated.summary, "CLI result");
    assert_eq!(fs::read_dir(temp.join("cache")).unwrap().count(), 1);
    assert_eq!(generated, run());
    assert_eq!(fs::read_to_string(temp.join("calls")).unwrap(), "called\n");
    fs::remove_dir_all(temp).unwrap();
}
