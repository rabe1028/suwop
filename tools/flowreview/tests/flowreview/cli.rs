use crate::support::{Flows, PROFILES, locate};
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
fn check_rejects_wait_checks_on_other_actions() {
    for (action, verb) in [
        ("tap: open", "tap"),
        ("type: field, text: hello", "type"),
        ("swipe: up", "swipe"),
        ("back: true", "back"),
    ] {
        for key in ["forbid", "expect"] {
            let home = HOME.replace("{tap: open}", &format!("{{{action}, {key}: []}}"));
            let flows = Flows::with(&[("home.yaml", &home)]);
            let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
            assert_eq!(output.status.code(), Some(1), "{verb} with {key}");
            let stderr = text(&output.stderr);
            assert!(
                stderr.contains(&format!("`{key}` does not belong to a {verb} action")),
                "{stderr}"
            );
        }
    }
}

#[test]
fn check_rejects_hittable_in_wait_checks() {
    for key in ["forbid", "expect"] {
        for flag in ["true", "false"] {
            let matcher = format!("{{id: share, hittable: {flag}}}");
            let home = HOME.replace(
                "{tap: open}",
                &format!("{{wait: photo, {key}: [{matcher}]}}"),
            );
            let flows = Flows::with(&[("home.yaml", &home)]);
            let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
            assert_eq!(
                output.status.code(),
                Some(1),
                "wait {key} with hittable: {flag}"
            );
            let at = locate(&home, &matcher);
            let stderr = text(&output.stderr);
            assert!(
                stderr.contains(&format!(
                    "home.yaml:{}:{}: wait {key} matchers cannot use hittable",
                    at.line, at.column
                )),
                "{stderr}"
            );
        }
    }
}

#[test]
fn check_rejects_hittable_only_on_checked_wait_targets() {
    for flag in ["true", "false"] {
        let matcher = format!("{{id: photo, hittable: {flag}}}");
        for checks in [
            ", forbid: [stale]",
            ", expect: [share]",
            ", forbid: [], expect: []",
        ] {
            let home = HOME.replace("{tap: open}", &format!("{{wait: {matcher}{checks}}}"));
            let flows = Flows::with(&[("home.yaml", &home)]);
            let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
            let stderr = text(&output.stderr);
            if checks == ", forbid: [], expect: []" {
                assert!(output.status.success(), "{stderr}");
            } else {
                let at = locate(&home, &matcher);
                assert_eq!(output.status.code(), Some(1), "hittable: {flag}{checks}");
                assert!(
                    stderr.contains(&format!(
                        "home.yaml:{}:{}: checked wait target matchers cannot use hittable",
                        at.line, at.column
                    )),
                    "{stderr}"
                );
            }
        }
    }
}

#[test]
fn check_rejects_hittable_in_forbid_matchers() {
    for flag in ["true", "false"] {
        let matcher = format!("{{id: privateName, hittable: {flag}}}");
        let home = HOME.replace(
            "id: startScreen}]}",
            &format!("id: startScreen}}]}}, forbid: [{matcher}]"),
        );
        let flows = Flows::with(&[("home.yaml", &home)]);
        let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
        assert_eq!(output.status.code(), Some(1));
        let position = locate(&home, &matcher);
        let stderr = text(&output.stderr);
        assert!(
            stderr.contains(&format!(
                "home.yaml:{}:{}: forbid matchers cannot use hittable",
                position.line, position.column
            )),
            "{stderr}"
        );
    }
}

#[test]
fn check_uses_app_language_for_labels_and_launch_language_for_traits() {
    let home = HOME
        .replace("title: Home", "title: Home\nlanguage: ja")
        .replace("{id: startScreen}", "{role: button, label: 写真}")
        .replace("name: Close, do:", "name: Close, only: {language: en}, do:");
    let profiles = PROFILES.replace(
        "language: ja, region: JP, text_size: L",
        "language: en, app_language: ja, region: US, text_size: L",
    );
    let flows = Flows::with(&[("home.yaml", &home), ("profiles.yaml", &profiles)]);
    let dir = flows.dir().to_str().unwrap();
    let output = flowreview(&["check", dir]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(stdout.contains("home on mac: 1 path covers 2 of 2 transitions"));
    assert!(stdout.contains("home on phone: 1 path covers 1 of 1 transition"));
}

#[test]
fn check_and_plan_reject_a_mismatched_app_language() {
    let home = HOME
        .replace("title: Home", "title: Home\nlanguage: ja")
        .replace("{id: startScreen}", "{role: button, label: 写真}");
    let profiles = PROFILES.replace("text_size: L", "text_size: L, app_language: en");
    let flows = Flows::with(&[("home.yaml", &home), ("profiles.yaml", &profiles)]);
    let dir = flows.dir().to_str().unwrap();
    for args in [&["check", dir][..], &["plan", dir, "--profile", "mac"][..]] {
        let output = flowreview(args);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(output.stdout, b"");
        let stderr = text(&output.stderr);
        assert!(stderr.contains("labels are in ja"), "{stderr}");
        assert!(stderr.contains("profile mac"), "{stderr}");
        assert!(stderr.contains("en"), "{stderr}");
    }
}

#[test]
fn app_language_does_not_change_plan_bytes() {
    let original = Flows::with(&[("home.yaml", HOME)]);
    let profiles = PROFILES.replace("text_size: L", "text_size: L, app_language: en");
    let explicit = Flows::with(&[("home.yaml", HOME), ("profiles.yaml", &profiles)]);
    let plan = |flows: &Flows| {
        let output = flowreview(&["plan", flows.dir().to_str().unwrap(), "--profile", "mac"]);
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        output.stdout
    };
    assert_eq!(plan(&original), plan(&explicit));
}

#[test]
fn profiles_prints_ids_in_id_order() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let output = flowreview(&["profiles", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(output.stdout, b"mac\nphone\n");
    assert_eq!(output.stderr, b"");
}

#[test]
fn profiles_reports_load_errors_like_check() {
    let flows = Flows::with(&[("home.yaml", &HOME.replace("do:", "doo:"))]);
    let dir = flows.dir().to_str().unwrap();
    let output = flowreview(&["profiles", dir]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    assert_eq!(output.stderr, flowreview(&["check", dir]).stderr);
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
fn check_accepts_a_return_from_an_isolated_via_context() {
    let home = HOME.replace("title: Home", "title: Home\nisolated: true")
        + "  - {from: detail, to: other/start, name: Enter, do: []}\n";
    let other = HOME
        .replace("context: home", "context: other")
        .replace("title: Home", "title: Other\nisolated: true")
        .replace("launch: [--fixture]", "via: home/detail")
        + "  - {from: start, to: home/detail, name: Return, do: []}\n";
    let flows = Flows::with(&[("home.yaml", &home), ("other.yaml", &other)]);

    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("other on phone: 2 paths cover 3 of 3 transitions"),
        "{stdout}"
    );
}

fn assert_transition_into_isolation_diagnostic(condition: &str, external_condition: &str) {
    let home = HOME.replace("title: Home", "title: Home\nisolated: true");
    let other = HOME
        .replace("context: home", "context: other")
        .replace("states:", "  external: {via: extra/detail}\nstates:")
        .replace(
            "transitions:",
            &format!(
                "  external: {{title: External, identify: {{all: [external]}}{external_condition}}}\ntransitions:"
            ),
        )
        + "  - {from: external, to: start, name: Continue, do: []}\n"
        + &format!("  - {{from: start, to: home/detail, name: Enter, do: [], {condition}}}\n");
    let extra = HOME
        .replace("context: home", "context: extra")
        .replace("--fixture", "--extra-fixture")
        + "  - {from: detail, to: other/external, name: Enter, do: []}\n";
    let flows = Flows::with(&[
        ("home.yaml", &home),
        ("other.yaml", &other),
        ("extra.yaml", &extra),
    ]);

    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(1));
    let at = locate(&other, "{from: start, to: home/detail");
    assert_eq!(
        text(&output.stderr),
        format!(
            "{}:{}:{}: transition \"Enter\" from other/start to home/detail enters an isolated context whose launch set lacks [\"--extra-fixture\"]\n1 error found\n",
            flows.file("other.yaml").display(),
            at.line,
            at.column
        )
    );
}

#[test]
fn check_reports_a_cross_context_transition_into_isolation_with_position() {
    assert_transition_into_isolation_diagnostic("only: {platform: macos}", "");
}

#[test]
fn check_reports_a_transition_into_isolation_dropped_by_all_profiles() {
    assert_transition_into_isolation_diagnostic(
        "only: {platform: macos}, except: {platform: macos}",
        "",
    );
}

#[test]
fn check_reports_a_transition_into_isolation_whose_inherited_entry_every_profile_drops() {
    assert_transition_into_isolation_diagnostic(
        "only: {platform: macos}, except: {platform: macos}",
        ", only: {platform: macos}, except: {platform: macos}",
    );
}

#[test]
fn check_accepts_a_non_isolated_source_with_a_subset_of_launches() {
    let home = HOME
        .replace("title: Home", "title: Home\nisolated: true")
        .replace("states:", "  detail: {launch: [--extra-fixture]}\nstates:");
    let other = HOME.replace("context: home", "context: other")
        + "  - {from: start, to: home/detail, name: Enter, do: []}\n";
    let flows = Flows::with(&[("home.yaml", &home), ("other.yaml", &other)]);

    let output = flowreview(&["check", flows.dir().to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let stdout = text(&output.stdout);
    assert!(
        stdout.contains("other on phone: 2 paths cover 3 of 3 transitions"),
        "{stdout}"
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
        &["profiles"],
        &["plan", "flows", "--context"],
        &["lint", "flows"],
    ] {
        let output = flowreview(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(text(&output.stderr).starts_with("usage:"), "{args:?}");
    }
}
