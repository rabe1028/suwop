use crate::support::Flows;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const HOME: &str = "\
context: home
title: Home
entries:
  start: {launch: [--fixture]}
states:
  start: {title: Start, identify: {all: [{id: startScreen}]}}
  detail: {title: Detail, identify: {all: [{id: detailScreen}]}}
transitions:
  - {from: start, to: detail, name: Open, do: [{tap: open}]}
  - {from: detail, to: start, name: Close, do: [{back: true}]}
";

const ARRIVED: &str = r#"{"kind": "arrived"}"#;
const TIMED_OUT: &str = r#"{"kind": "timed_out"}"#;
const NOT_RUN: &str = r#"{"kind": "not_run"}"#;

struct Capture {
    dir: PathBuf,
}

impl Capture {
    fn of(flows: &Flows, profile: &str, arrivals: [(&str, Option<&[&str]>); 3]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "trace-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::create_dir_all(dir.join("trees")).unwrap();
        fs::create_dir_all(dir.join("shots")).unwrap();
        let recorded: Vec<String> = arrivals
            .iter()
            .enumerate()
            .map(|(step, (outcome, screen))| {
                let snapshot = screen.map_or_else(
                    || "null".to_owned(),
                    |ids| {
                        let tree = format!("trees/p01-{step}.json");
                        let shot = format!("shots/p01-{step}.png");
                        fs::write(dir.join(&tree), tree_with(ids)).unwrap();
                        fs::write(dir.join(&shot), ids.join(",")).unwrap();
                        format!(r#"{{"shot": "{shot}", "tree": "{tree}"}}"#)
                    },
                );
                format!(r#"{{"outcome": {outcome}, "snapshot": {snapshot}}}"#)
            })
            .collect();
        let digest = if profile == "tablet" {
            String::new()
        } else {
            flows.plan_digest(profile, None)
        };
        let trace = format!(
            r#"{{"version": 1, "plan_digest": "{digest}",
              "provenance": {{"app_sha": "a", "runner_sha": "b",
                "toolchain": {{"xcode": "27.2", "runtime": "iOS-27-2", "device": "iPhone-17-Pro"}},
                "profile": "{profile}"}},
              "paths": [{{"id": "p01", "entry": "home/start", "launch": {},
                "steps": [
                  {{"edge": {{"from": "home/start", "name": "Open", "to": "home/detail"}}, "reach": [], "arrival": {}}},
                  {{"edge": {{"from": "home/detail", "name": "Close", "to": "home/start"}}, "reach": [], "arrival": {}}}
                ]}}]}}"#,
            recorded[0], recorded[1], recorded[2]
        );
        fs::write(dir.join("trace.json"), trace).unwrap();
        Self { dir }
    }

    fn verify(&self, flows: &Flows) -> Output {
        self.verify_with(flows, &[])
    }

    fn verify_with(&self, flows: &Flows, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_flowreview"))
            .arg("verify")
            .arg(flows.dir())
            .arg("--trace")
            .arg(&self.dir)
            .args(options)
            .output()
            .unwrap()
    }

    fn unsettle_first_step(&self) {
        let file = self.dir.join("trace.json");
        let mut trace: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        trace["paths"][0]["steps"][0]["arrival"]["snapshot"]["settled"] = false.into();
        fs::write(file, trace.to_string()).unwrap();
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn tree_with(ids: &[&str]) -> String {
    let children: Vec<String> = ids
        .iter()
        .map(|id| {
            format!(
                r#"{{"role": "other", "id": "{id}", "label": "", "value": null, "enabled": true,
                    "selected": false, "frame": {{"x": 0, "y": 0, "width": 10, "height": 10}}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"root": {{"role": "application", "id": null, "label": "Home", "enabled": true, "selected": false,
            "frame": {{"x": 0, "y": 0, "width": 402, "height": 874}}, "children": [{}]}}, "probes": []}}"#,
        children.join(", ")
    )
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

const CHECKED_WAIT: &str =
    "{wait: photo, forbid: [{id: {prefix: stale}}], expect: [{id: share, enabled: true}]}";

fn wait_capture(actions: &str, outcome: &str) -> (Flows, Capture) {
    let home = HOME.replace("{tap: open}", actions);
    let flows = Flows::with(&[("home.yaml", &home)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (outcome, Some(&["detailScreen"])),
            if outcome == ARRIVED {
                (ARRIVED, Some(&["startScreen"]))
            } else {
                (NOT_RUN, None)
            },
        ],
    );
    (flows, capture)
}

fn save_wait_tree(capture: &Capture, action: usize, tree: &str) {
    let evidence = format!("trees/p01-1-wait{action}.json");
    record_wait_tree(capture, &action.to_string(), &evidence);
    fs::write(capture.dir.join(evidence), tree).unwrap();
}

fn record_wait_tree(capture: &Capture, action: &str, evidence: &str) {
    let file = capture.dir.join("trace.json");
    let mut trace: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    trace["paths"][0]["steps"][0]["wait_trees"][action] = evidence.into();
    fs::write(file, trace.to_string()).unwrap();
}

#[test]
fn wait_forbid_fails_even_when_the_arrival_is_clean() {
    let (flows, capture) = wait_capture(&format!("{{tap: open}}, {CHECKED_WAIT}"), ARRIVED);
    save_wait_tree(&capture, 1, &tree_with(&["photo", "share", "staleRaster"]));
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stdout));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains(r#"wait action 1: forbidden element {"id":{"prefix":"stale"}} in trees/p01-1-wait1.json"#),
        "{stdout}"
    );
    assert!(stdout.contains("ok p01 step 2: expected home/start"));
}

#[test]
fn wait_expect_fails_when_the_expected_element_is_missing() {
    let (flows, capture) = wait_capture(CHECKED_WAIT, ARRIVED);
    save_wait_tree(&capture, 0, &tree_with(&["photo"]));
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stdout));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains(r#"wait action 0: unmet expectation {"id":"share","enabled":true} in trees/p01-1-wait0.json"#),
        "{stdout}"
    );
}

#[test]
fn wait_checks_pass_on_their_own_trees() {
    let (flows, capture) = wait_capture(
        &format!("{CHECKED_WAIT}, {{wait: photo, present: false, expect: [close]}}"),
        ARRIVED,
    );
    save_wait_tree(&capture, 0, &tree_with(&["photo", "share"]));
    save_wait_tree(&capture, 1, &tree_with(&["close"]));
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(text(&output.stdout).contains("3 arrivals passed"));
}

#[test]
fn wait_with_checks_requires_a_saved_tree() {
    let (flows, capture) = wait_capture(CHECKED_WAIT, ARRIVED);
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("p01 step 1: wait action 0 has no saved tree"),
        "{stderr}"
    );
}

#[test]
fn wait_tree_must_satisfy_the_wait() {
    for (wait, ids) in [
        (CHECKED_WAIT, &["share"][..]),
        (
            "{wait: photo, present: false, expect: [share]}",
            &["photo", "share"][..],
        ),
    ] {
        let (flows, capture) = wait_capture(wait, ARRIVED);
        save_wait_tree(&capture, 0, &tree_with(ids));
        let output = capture.verify(&flows);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(output.stdout, b"");
        let stderr = text(&output.stderr);
        assert!(
            stderr.contains("trees/p01-1-wait0.json does not satisfy wait action 0"),
            "{stderr}"
        );
    }
}

#[test]
fn checked_wait_evidence_needs_only_the_tree_root() {
    let (flows, capture) = wait_capture(CHECKED_WAIT, ARRIVED);
    let tree: Value = serde_json::from_str(&tree_with(&["photo", "share"])).unwrap();
    save_wait_tree(&capture, 0, &json!({"root": tree["root"]}).to_string());
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(text(&output.stdout).contains("3 arrivals passed"));
}

fn assert_wait_trace_error(capture: &Capture, flows: &Flows, problem: &str) {
    let output = capture.verify(flows);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert_eq!(output.stdout, b"");
    let dir = capture.dir.canonicalize().unwrap();
    assert!(
        stderr.contains(&format!("{}: p01 step 1: {problem}", dir.display())),
        "{stderr}"
    );
}

#[test]
fn wait_tree_filename_must_match_its_path_step_and_action() {
    let (flows, capture) = wait_capture(
        &format!("{CHECKED_WAIT}, {{tap: open}}, {CHECKED_WAIT}"),
        ARRIVED,
    );
    let clean_tree = tree_with(&["photo", "share"]);
    save_wait_tree(&capture, 2, &clean_tree);
    for file in [
        "trees/p01-1-wait2.json",
        "trees/p02-1-wait0.json",
        "trees/p01-2-wait0.json",
        "trees/./p01-1-wait0.json",
    ] {
        record_wait_tree(&capture, "0", file);
        fs::write(capture.dir.join(file), &clean_tree).unwrap();
        assert_wait_trace_error(
            &capture,
            &flows,
            &format!("wait action 0 saved tree is {file:?}, expected \"trees/p01-1-wait0.json\""),
        );
    }
}

#[test]
fn wait_tree_keys_must_be_completed_checked_actions() {
    for (actions, outcome, key) in [
        ("{tap: open}", ARRIVED, "0"),
        ("{wait: photo}", ARRIVED, "0"),
        (CHECKED_WAIT, ARRIVED, "1"),
        (CHECKED_WAIT, ARRIVED, "00"),
        (CHECKED_WAIT, ARRIVED, "unknown"),
        (
            CHECKED_WAIT,
            r#"{"kind":"action_failed","action":0,"message":"photo is still absent"}"#,
            "0",
        ),
        (CHECKED_WAIT, NOT_RUN, "0"),
    ] {
        let (flows, capture) = wait_capture(actions, outcome);
        if actions == CHECKED_WAIT && outcome == ARRIVED {
            save_wait_tree(&capture, 0, &tree_with(&["photo", "share"]));
        }
        record_wait_tree(&capture, key, &format!("trees/p01-1-wait{key}.json"));
        assert_wait_trace_error(
            &capture,
            &flows,
            &format!("unexpected wait tree for action {key:?}"),
        );
    }
}

#[test]
fn wait_timeout_keeps_checks_for_completed_actions() {
    let (flows, capture) = wait_capture(
        &format!("{CHECKED_WAIT}, {{wait: close, expect: [photo]}}"),
        r#"{"kind":"action_failed","action":1,"message":"close is still absent"}"#,
    );
    save_wait_tree(&capture, 0, &tree_with(&["photo", "share", "staleRaster"]));
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    assert_eq!(output.stderr, b"");
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("action_failed [1]: close is still absent"),
        "{stdout}"
    );
    assert!(
        stdout.contains("wait action 0: forbidden element"),
        "{stdout}"
    );
}

#[test]
fn arrival_timeout_reports_failed_checks_from_earlier_waits() {
    let (flows, capture) = wait_capture(
        &format!("{CHECKED_WAIT}, {{tap: open}}, {CHECKED_WAIT}"),
        TIMED_OUT,
    );
    save_wait_tree(&capture, 0, &tree_with(&["photo", "share", "staleRaster"]));
    save_wait_tree(&capture, 2, &tree_with(&["photo", "share", "staleBadge"]));
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    assert_eq!(output.stderr, b"");
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains(
            r#"FAIL p01 step 1: expected home/detail, timed_out, reached home/detail, wait action 0: forbidden element {"id":{"prefix":"stale"}} in trees/p01-1-wait0.json, wait action 2: forbidden element {"id":{"prefix":"stale"}} in trees/p01-1-wait2.json"#
        ),
        "{stdout}"
    );
}

#[test]
fn wait_tree_must_not_resolve_through_a_link() {
    let (flows, capture) = wait_capture(
        &format!("{CHECKED_WAIT}, {{tap: open}}, {CHECKED_WAIT}"),
        ARRIVED,
    );
    let clean_tree = tree_with(&["photo", "share"]);
    save_wait_tree(&capture, 2, &clean_tree);
    record_wait_tree(&capture, "0", "trees/p01-1-wait0.json");
    let link = capture.dir.join("trees/p01-1-wait0.json");
    std::os::unix::fs::symlink("p01-1-wait2.json", &link).unwrap();
    let resolved = capture
        .dir
        .join("trees/p01-1-wait2.json")
        .canonicalize()
        .unwrap();
    assert_wait_trace_error(
        &capture,
        &flows,
        &format!(
            "wait action 0: trees/p01-1-wait0.json resolves to {}",
            resolved.display()
        ),
    );

    let outside = capture.dir.with_extension("outside.json");
    fs::write(&outside, &clean_tree).unwrap();
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert_wait_trace_error(
        &capture,
        &flows,
        "wait action 0: artifact outside trace: trees/p01-1-wait0.json",
    );
    fs::remove_file(outside).unwrap();
}

fn forbidden_capture(detail: &[&str]) -> (Flows, Capture) {
    let home = HOME
        .replace(
            "id: startScreen}]}",
            "id: startScreen}]}, forbid: [privateName]",
        )
        .replace(
            "id: detailScreen}]}",
            "id: detailScreen}]}, forbid: [{id: {prefix: private}, role: other}]",
        );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(detail)),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    (flows, capture)
}

fn save_forbidden_launch_tree(capture: &Capture, ids: &[&str]) {
    let evidence = "trees/p01-0-forbidden.json";
    let file = capture.dir.join("trace.json");
    let mut trace: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    trace["paths"][0]["launch"]["forbidden_tree"] = evidence.into();
    fs::write(file, trace.to_string()).unwrap();
    fs::write(capture.dir.join(evidence), tree_with(ids)).unwrap();
}

#[test]
fn fails_when_only_the_saved_forbidden_tree_contains_a_match() {
    let (flows, capture) = forbidden_capture(&["detailScreen"]);
    save_forbidden_launch_tree(&capture, &["startScreen", "privateName"]);
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains(
            r#"FAIL p01 step 0: expected home/start, arrived, reached home/start, forbidden element {"id":"privateName"} in trees/p01-0-forbidden.json"#
        ),
        "{stdout}"
    );
    assert!(stdout.contains("ok p01 step 2: expected home/start"));
}

#[test]
fn fails_when_only_the_snapshot_tree_contains_a_forbidden_match() {
    let (flows, capture) = forbidden_capture(&["detailScreen", "privateName"]);
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains(
            r#"FAIL p01 step 1: expected home/detail, arrived, reached home/detail, forbidden element {"id":{"prefix":"private"},"role":"other"} in trees/p01-1.json"#
        ),
        "{stdout}"
    );
}

#[test]
fn rejects_a_saved_forbidden_tree_without_a_match() {
    let (flows, capture) = forbidden_capture(&["detailScreen"]);
    save_forbidden_launch_tree(&capture, &["startScreen", "privateOther"]);
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("trees/p01-0-forbidden.json contains no forbidden element for home/start"),
        "{stderr}"
    );
}

#[test]
fn passes_when_forbidden_matchers_are_absent() {
    let (flows, capture) = forbidden_capture(&["detailScreen", "almost-privateName"]);
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
    assert!(text(&output.stdout).contains("3 arrivals passed"));
}

#[test]
fn passes_when_every_arrival_classifies_as_its_state() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "ok p01 step 0: expected home/start, arrived, reached home/start\n\
         ok p01 step 1: expected home/detail, arrived, reached home/detail\n\
         ok p01 step 2: expected home/start, arrived, reached home/start\n\
         3 arrivals passed\n"
    );
}

#[test]
fn rejects_a_trace_after_the_planned_action_changes() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    fs::write(
        flows.file("home.yaml"),
        HOME.replace("tap: open", "tap: changed"),
    )
    .unwrap();
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("captured from other flows and must be captured again"));
}

#[test]
fn accepts_a_context_plan_but_rejects_changed_path_ids_entries_and_steps() {
    let other = HOME
        .replace("context: home", "context: other")
        .replace("Screen", "OtherScreen");
    let flows = Flows::with(&[("home.yaml", HOME), ("other.yaml", &other)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let file = capture.dir.join("trace.json");
    let mut trace: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let digest = flows.plan_digest("phone", Some("home"));
    assert_ne!(trace["plan_digest"], digest);
    trace["plan_digest"] = digest.into();
    fs::write(&file, trace.to_string()).unwrap();
    let output = capture.verify(&flows);
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );

    for (pointer, replacement) in [
        ("/paths/0/id", "renamed"),
        ("/paths/0/entry", "home/detail"),
        ("/paths/0/steps/0/edge/name", "Renamed"),
    ] {
        let mut edited = trace.clone();
        *edited.pointer_mut(pointer).unwrap() = replacement.into();
        fs::write(&file, edited.to_string()).unwrap();
        let output = capture.verify(&flows);
        assert_eq!(output.status.code(), Some(1), "{pointer}");
        assert_eq!(text(&output.stdout), "", "{pointer}");
        assert!(
            text(&output.stderr).contains("captured from other flows and must be captured again"),
            "{pointer}: {}",
            text(&output.stderr)
        );
    }
    let steps = trace["paths"][0]["steps"].as_array_mut().unwrap();
    steps.swap(0, 1);
    fs::write(&file, trace.to_string()).unwrap();
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("captured from other flows and must be captured again"));
}

#[test]
fn reports_an_unsettled_screenshot_without_failing_the_arrival() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    capture.unsettle_first_step();

    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "ok p01 step 0: expected home/start, arrived, reached home/start\n\
         ok p01 step 1: expected home/detail, arrived, reached home/detail, screenshot did not settle\n\
         ok p01 step 2: expected home/start, arrived, reached home/start\n\
         3 arrivals passed\n"
    );
}

#[test]
fn fails_an_unsettled_screenshot_when_settled_is_required() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    assert_eq!(
        capture.verify_with(&flows, &["--settled"]).status.code(),
        Some(0)
    );
    capture.unsettle_first_step();

    let output = capture.verify_with(&flows, &["--settled"]);
    assert_eq!(output.status.code(), Some(1), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "ok p01 step 0: expected home/start, arrived, reached home/start\n\
         FAIL p01 step 1: expected home/detail, arrived, reached home/detail, screenshot did not settle\n\
         ok p01 step 2: expected home/start, arrived, reached home/start\n\
         1 of 3 arrivals failed\n"
    );
}

#[test]
fn names_the_state_a_timed_out_step_reached_instead() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (TIMED_OUT, Some(&["startScreen"])),
            (NOT_RUN, None),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "ok p01 step 0: expected home/start, arrived, reached home/start\n\
         FAIL p01 step 1: expected home/detail, timed_out, reached home/start\n\
         FAIL p01 step 2: expected home/start, not_run, no snapshot\n\
         2 of 3 arrivals failed\n"
    );
}

#[test]
fn names_an_unlinked_error_state_in_a_timed_out_snapshot() {
    let home = HOME.replace(
        "transitions:",
        "  loadError: {title: Load error, identify: {all: [loadError]}}\ntransitions:",
    );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (TIMED_OUT, Some(&["loadError"])),
            (NOT_RUN, None),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stdout),
        "ok p01 step 0: expected home/start, arrived, reached home/start\n\
         FAIL p01 step 1: expected home/detail, timed_out, reached home/loadError\n\
         FAIL p01 step 2: expected home/start, not_run, no snapshot\n\
         2 of 3 arrivals failed\n"
    );
}

#[test]
fn fails_an_arrival_that_classifies_as_another_state() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout)
            .contains("FAIL p01 step 1: expected home/detail, arrived, reached home/start\n"),
        "{}",
        text(&output.stdout)
    );
}

#[test]
fn names_the_fingerprint_of_an_unknown_screen() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (TIMED_OUT, Some(&["settings", "notifications"])),
            (NOT_RUN, None),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout).contains(
            "FAIL p01 step 1: expected home/detail, timed_out, \
             reached an unknown screen [other:notifications, other:settings]\n"
        ),
        "{}",
        text(&output.stdout)
    );
}

#[test]
fn names_the_candidates_of_an_ambiguous_screen() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["startScreen", "detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout).contains(
            "FAIL p01 step 1: expected home/detail, arrived, \
             reached an ambiguous screen: home/detail, home/start\n"
        ),
        "{}",
        text(&output.stdout)
    );
}

#[test]
fn reports_a_failed_action_without_a_snapshot() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (
                r#"{"kind": "action_failed", "action": 0, "message": "no element matches {id: open}"}"#,
                None,
            ),
            (NOT_RUN, None),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout).contains(
            "FAIL p01 step 1: expected home/detail, \
             action_failed [0]: no element matches {id: open}, no snapshot\n"
        ),
        "{}",
        text(&output.stdout)
    );
}

#[test]
fn fails_an_arrival_that_misses_an_expectation_of_its_state() {
    let flows = Flows::with(&[(
        "home.yaml",
        &HOME.replace(
            "identify: {all: [{id: detailScreen}]}}",
            "identify: {all: [{id: detailScreen}]}, expect: [{id: savedBadge}]}",
        ),
    )]);
    let met = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen", "savedBadge"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let output = met.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
    let unmet = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let output = unmet.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        text(&output.stdout).contains(
            "FAIL p01 step 1: expected home/detail, arrived, reached home/detail, \
             unmet expectation {\"id\":\"savedBadge\"}\n"
        ),
        "{}",
        text(&output.stdout)
    );
}

#[test]
fn verifies_each_new_expectation_against_the_arrived_tree() {
    let home = HOME
        .replace("title: Home\n", "title: Home\nlanguage: ja\n")
        .replace(
            "identify: {all: [{id: detailScreen}]}}",
            "identify: {all: [detailScreen]}, expect: [{label: {contains: 保存}}, \
             {id: {prefix: appleVisibilityInspect-}}, {id: detailScreen, selected: true}]}",
        );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (
                ARRIVED,
                Some(&["detailScreen", "appleVisibilityInspect-1234"]),
            ),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let file = capture.dir.join("trees/p01-1.json");
    let mut tree: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    tree["root"]["children"][0]["label"] = json!("変更を保存しました");
    tree["root"]["children"][0]["selected"] = json!(true);
    fs::write(&file, tree.to_string()).unwrap();
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stdout));
    assert!(text(&output.stdout).ends_with("3 arrivals passed\n"));

    for (child, field, wrong, expectation) in [
        (
            0,
            "label",
            json!("変更しました"),
            r#"{"label":{"contains":"保存"}}"#,
        ),
        (
            1,
            "id",
            json!("other-appleVisibilityInspect-1234"),
            r#"{"id":{"prefix":"appleVisibilityInspect-"}}"#,
        ),
        (
            0,
            "selected",
            json!(false),
            r#"{"id":"detailScreen","selected":true}"#,
        ),
    ] {
        let mut wrong_tree = tree.clone();
        wrong_tree["root"]["children"][child][field] = wrong;
        fs::write(&file, wrong_tree.to_string()).unwrap();
        let output = capture.verify(&flows);
        let stdout = text(&output.stdout);
        assert_eq!(output.status.code(), Some(1), "{field}: {stdout}");
        assert!(
            stdout.contains(&format!(
                "FAIL p01 step 1: expected home/detail, arrived, reached home/detail, unmet expectation {expectation}\n"
            )),
            "{field}: {stdout}"
        );
        assert!(stdout.ends_with("1 of 3 arrivals failed\n"), "{stdout}");
    }
}

#[test]
fn rejects_a_trace_from_a_profile_the_flows_do_not_declare() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "tablet",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        "flowreview: the trace was captured on profile tablet, which the flows do not declare\n"
    );
}

#[test]
fn names_the_missing_trace_directory() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture {
        dir: flows.file("missing-trace"),
    };
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert!(
        text(&output.stderr).contains(&format!("{}:", capture.dir.display())),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn rejects_an_unsupported_trace_or_one_with_no_paths() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let capture = Capture::of(
        &flows,
        "phone",
        [
            (ARRIVED, Some(&["startScreen"])),
            (ARRIVED, Some(&["detailScreen"])),
            (ARRIVED, Some(&["startScreen"])),
        ],
    );
    let file = capture.dir.join("trace.json");
    let mut trace: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    trace["version"] = 2.into();
    fs::write(&file, trace.to_string()).unwrap();
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("trace version 2; this flowreview reads version 1"));
    trace["version"] = 1.into();
    trace["paths"] = serde_json::json!([]);
    fs::write(&file, trace.to_string()).unwrap();
    let output = capture.verify(&flows);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("captured from other flows and must be captured again"));
}

#[test]
fn usage_errors_exit_with_2() {
    for args in [
        &["verify"][..],
        &["verify", "flows"],
        &["verify", "--trace"],
        &[
            "verify",
            "flows",
            "--trace",
            "dir",
            "--settled",
            "--settled",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_flowreview"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(text(&output.stderr).starts_with("usage:"), "{args:?}");
    }
}
