use crate::support::{Flows, locate};
use std::process::{Command, Output};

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

fn flowreview(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flowreview"))
        .args(args)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn check_prints_counts_and_coverage_for_valid_flows() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        format!(
            "{}: 1 context, 2 states, 2 transitions, 0 conditional parts, 2 profiles\n\
             home on mac: 1 path covers 2 of 2 transitions\n\
             home on phone: 1 path covers 2 of 2 transitions\n",
            flows.dir().display()
        )
    );
}

#[test]
fn check_reports_a_misspelled_key_with_file_line_and_column() {
    let home = HOME.replace("name: Open, do:", "name: Open, doo:");
    let flows = Flows::with(&[("home.yaml", &home)]);
    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let at = locate(&home, "doo");
    let stderr = text(&output.stderr);
    let prefix = format!(
        "{}:{}:{}: unknown field `doo`",
        flows.file("home.yaml").display(),
        at.line,
        at.column
    );
    assert!(stderr.starts_with(&prefix), "{stderr}");
    assert!(stderr.ends_with("1 error found\n"), "{stderr}");
}

#[test]
fn check_reports_a_dangling_to_with_file_line_and_column() {
    let home = HOME.replace("to: detail", "to: details");
    let flows = Flows::with(&[("home.yaml", &home)]);
    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let at = locate(&home, "details");
    assert_eq!(
        text(&output.stderr),
        format!(
            "{}:{}:{}: context home has no state details\n1 error found\n",
            flows.file("home.yaml").display(),
            at.line,
            at.column
        )
    );
}

#[test]
fn check_reports_plan_errors() {
    let home = HOME.replace("{from: detail, to: start", "{from: detail, to: detail");
    let home = home.replace(
        "{from: start, to: detail, name: Open",
        "{from: start, to: start, name: Open",
    );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("on profile phone, no entry reaches transition \"Close\""),
        "{stderr}"
    );
    assert!(stderr.ends_with("2 errors found\n"), "{stderr}");
}

#[test]
fn plan_prints_the_plan_as_json() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let output = flowreview(&[
        "plan",
        flows.dir().to_str().unwrap(),
        "--context",
        "home",
        "--profile",
        "phone",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let plan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(plan["contexts"], serde_json::json!(["home"]));
    assert_eq!(
        plan["paths"][0]["launch"],
        serde_json::json!(["--fixture", "--large-text"])
    );
}

#[test]
fn plan_without_a_context_covers_every_context() {
    let away = "\
context: away
title: Away
entries:
  lobby: {launch: [--away]}
states:
  lobby: {title: Lobby, identify: {all: [{id: lobby}]}}
transitions:
  - {from: lobby, to: home/start, name: Go home, do: [{tap: home}]}
";
    let flows = Flows::with(&[("home.yaml", HOME), ("away.yaml", away)]);
    let output = flowreview(&["plan", flows.dir().to_str().unwrap(), "--profile", "phone"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let plan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(plan["contexts"], serde_json::json!(["away", "home"]));
    let walked: Vec<Vec<&str>> = plan["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| {
            path["steps"]
                .as_array()
                .unwrap()
                .iter()
                .map(|step| step["edge"]["name"].as_str().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(walked, vec![vec!["Go home"], vec!["Open", "Close"]]);
}

#[test]
fn plan_names_the_declared_contexts_for_an_unknown_context() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let output = flowreview(&[
        "plan",
        flows.dir().to_str().unwrap(),
        "--profile",
        "phone",
        "--context",
        "away",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text(&output.stderr),
        "flowreview: no context away; the flows declare home\n"
    );
}

#[test]
fn usage_errors_exit_with_2() {
    for args in [
        &[][..],
        &["check"],
        &["plan", "flows", "--context"],
        &["lint", "flows"],
    ] {
        let output = flowreview(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(text(&output.stderr).starts_with("usage:"), "{args:?}");
    }
}
