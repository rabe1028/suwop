use crate::support::Flows;
use flowreview::sha256::hex_digest;
use serde_json::{Value, json};
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn flowreview(command: &str) -> Command {
    let mut process = Command::new(env!("CARGO_BIN_EXE_flowreview"));
    process.arg(command);
    process
}

fn success(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn splits_whole_paths_by_arrivals_in_stable_plan_order() {
    let flows = Flows::with(&[]);
    let plan = flows.file("plan.json");
    let paths: Vec<_> = [3, 2, 5, 2, 4, 2]
        .into_iter()
        .enumerate()
        .map(|(index, arrivals)| json!({"id": format!("p{}", index + 1), "steps": vec![Value::Null; arrivals - 1]}))
        .collect();
    let bytes = serde_json::to_vec(&json!({"paths": paths})).unwrap();
    fs::write(&plan, &bytes).unwrap();
    let select = |shard| {
        let output = flowreview("shard")
            .arg(&plan)
            .args([shard, "2"])
            .output()
            .unwrap();
        success(&output);
        serde_json::from_slice::<Value>(&output.stdout).unwrap()
    };
    assert_eq!(select("1"), json!(["p2", "p3", "p4"]));
    assert_eq!(select("2"), json!(["p1", "p5", "p6"]));
    assert_eq!(fs::read(&plan).unwrap(), bytes);
}

fn branches(count: usize) -> String {
    let mut spec = String::from(
        "context: branch\ntitle: Branch\nentries:\n  home: {launch: [--seed]}\nstates:\n  home: {title: Home, identify: {all: [{id: home}]}}\n",
    );
    for index in 0..count {
        writeln!(
            spec,
            "  page{index}: {{title: Page {index}, identify: {{all: [page{index}]}}}}"
        )
        .unwrap();
    }
    spec.push_str("transitions:\n");
    for index in 0..count {
        writeln!(
            spec,
            "  - {{from: home, to: page{index}, name: Open {index}, do: [{{tap: page{index}}}]}}"
        )
        .unwrap();
    }
    spec
}

struct Capture {
    flows: Flows,
    traces: Vec<Value>,
    paths: Vec<Value>,
}

impl Capture {
    fn new() -> Self {
        let flows = Flows::with(&[("branch.yaml", &branches(4))]);
        let output = flowreview("plan")
            .arg(flows.dir())
            .args(["--profile", "phone"])
            .output()
            .unwrap();
        success(&output);
        let plan: Value = serde_json::from_slice(&output.stdout).unwrap();
        let paths: Vec<_> = plan["paths"].as_array().unwrap().iter().map(|path| {
            let id = path["id"].as_str().unwrap();
            json!({
                "id": id, "entry": path["entry"],
                "launch": {
                    "outcome": {"kind": "arrived"},
                    "snapshot": {"shot": format!("shots/{id}-0.png"), "tree": format!("trees/{id}-0.json"), "settled": false},
                    "forbidden_tree": format!("trees/{id}-0-forbidden.json"),
                },
                "steps": [{
                    "edge": path["steps"][0]["edge"], "reach": [],
                    "wait_trees": {"0": format!("trees/{id}-1-wait0.json")},
                    "arrival": {"outcome": {"kind": "timed_out"}},
                }],
            })
        }).collect();
        assert_eq!(paths.len(), 4);
        let traces = (0..2)
            .map(|index| {
                json!({
                    "version": 1, "plan_digest": hex_digest(&output.stdout),
                    "provenance": {
                        "app_sha": "app", "runner_sha": "runner",
                        "toolchain": plan["toolchain"], "profile": "phone",
                    },
                    "paths": paths.iter().skip(index).step_by(2).collect::<Vec<_>>(),
                })
            })
            .collect();
        let capture = Self {
            flows,
            traces,
            paths,
        };
        for (index, path) in capture.paths.iter().enumerate() {
            for file in evidence_files(path) {
                let from = capture
                    .flows
                    .file(&format!("shard{}/{file}", index % 2 + 1));
                fs::create_dir_all(from.parent().unwrap()).unwrap();
                fs::write(from, file).unwrap();
            }
        }
        capture
    }

    fn run(&self) -> Output {
        let mut command = flowreview("merge");
        command
            .arg(self.flows.dir())
            .arg("phone")
            .arg(self.flows.file("whole"));
        for (index, trace) in self.traces.iter().enumerate() {
            let shard = self.flows.file(&format!("shard{}", index + 1));
            fs::create_dir_all(&shard).unwrap();
            fs::write(shard.join("trace.json"), serde_json::to_vec(trace).unwrap()).unwrap();
            command.arg(shard);
        }
        command.output().unwrap()
    }

    fn rejects(&self, messages: &[&str]) {
        let output = self.run();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "merge unexpectedly succeeded");
        for message in messages {
            assert!(stderr.contains(message), "{stderr}");
        }
        assert!(!self.flows.file("whole/trace.json").exists());
    }
}

fn evidence_files(path: &Value) -> [&str; 4] {
    [
        &path["launch"]["snapshot"]["shot"],
        &path["launch"]["snapshot"]["tree"],
        &path["launch"]["forbidden_tree"],
        &path["steps"][0]["wait_trees"]["0"],
    ]
    .map(|file| file.as_str().unwrap())
}

#[test]
fn merges_version_one_traces_and_evidence_in_plan_order() {
    let capture = Capture::new();
    fs::write(capture.flows.file("shard1/trees/unused.json"), "unused").unwrap();
    fs::write(capture.flows.file("shard2/shots/p01-0.png"), "wrong shard").unwrap();
    success(&capture.run());
    let mut expected = capture.traces[0].clone();
    expected["paths"] = json!(capture.paths);
    let merged = fs::read(capture.flows.file("whole/trace.json")).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&merged).unwrap(), expected);
    for file in capture.paths.iter().flat_map(evidence_files) {
        assert_eq!(
            fs::read_to_string(capture.flows.file("whole").join(file)).unwrap(),
            file
        );
    }
    assert!(!capture.flows.file("whole/trees/unused.json").exists());
}

#[test]
fn rejects_a_shard_with_another_plan_digest() {
    let mut capture = Capture::new();
    capture.traces[1]["plan_digest"] = json!("another-plan");
    capture.rejects(&["plan digest"]);
}

#[test]
fn rejects_a_path_in_two_shards() {
    let mut capture = Capture::new();
    capture.traces[1]["paths"]
        .as_array_mut()
        .unwrap()
        .push(capture.paths[0].clone());
    capture.rejects(&["Flow phone shard 2/2", r#"unexpected paths ["p01"]"#]);
}

#[test]
fn rejects_a_missing_path() {
    let mut capture = Capture::new();
    capture.traces[0]["paths"] = json!([]);
    capture.rejects(&["Flow phone shard 1/2", r#"Missing paths ["p01", "p03"]"#]);
}

#[test]
fn rejects_a_full_trace_followed_by_an_empty_shard() {
    let mut capture = Capture::new();
    capture.traces[0]["paths"] = json!(capture.paths);
    capture.traces[1]["paths"] = json!([]);
    for file in capture
        .paths
        .iter()
        .skip(1)
        .step_by(2)
        .flat_map(evidence_files)
    {
        fs::rename(
            capture.flows.file(&format!("shard2/{file}")),
            capture.flows.file(&format!("shard1/{file}")),
        )
        .unwrap();
    }
    capture.rejects(&["Flow phone shard 1/2", r#"unexpected paths ["p02", "p04"]"#]);
}

#[test]
fn rejects_shard_paths_out_of_plan_order() {
    let mut capture = Capture::new();
    capture.traces[0]["paths"].as_array_mut().unwrap().reverse();
    capture.rejects(&["Flow phone shard 1/2", r#"recorded ["p03", "p01"]"#]);
}

#[test]
fn rejects_a_wait_tree_present_only_in_another_shard() {
    let capture = Capture::new();
    let file = "trees/p01-1-wait0.json";
    fs::rename(
        capture.flows.file(&format!("shard1/{file}")),
        capture.flows.file(&format!("shard2/{file}")),
    )
    .unwrap();
    capture.rejects(&["shard1/trees/p01-1-wait0.json"]);
}

#[test]
fn rejects_a_screenshot_present_only_in_another_shard() {
    let capture = Capture::new();
    fs::rename(
        capture.flows.file("shard1/shots/p01-0.png"),
        capture.flows.file("shard2/shots/p01-0.png"),
    )
    .unwrap();
    capture.rejects(&["shard1/shots/p01-0.png"]);
}

#[test]
fn rejects_shards_from_different_app_revisions() {
    let mut capture = Capture::new();
    capture.traces[1]["provenance"]["app_sha"] = json!("other-app");
    capture.rejects(&["inconsistent shard provenance"]);
}

#[test]
fn check_names_the_over_cap_shard_and_passes_after_adding_one() {
    let flows = Flows::with(&[("branch.yaml", &branches(16))]);
    let config = flows.file("counts.json");
    let check = |counts: &str, config: &Path| {
        fs::write(config, counts).unwrap();
        flowreview("check-shards")
            .arg(flows.dir())
            .arg(config)
            .output()
            .unwrap()
    };
    let output = check(r#"{"mac": 2, "phone": 1}"#, &config);
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("Flow phone 1/1 has 32 planned arrivals (cap 25). Add a shard."),
        "{error}"
    );
    let output = check(r#"{"mac": 2, "phone": 2}"#, &config);
    success(&output);
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Flow phone 2/2: 16 planned arrivals")
    );
}
