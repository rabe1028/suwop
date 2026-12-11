use crate::support::{Flows, context, profile};
use flowreview::classify::{Classification, classify, matches};
use flowreview::model::{Matcher, Role, Spec, StateRef};
use flowreview::plan::{ClassificationScope, plan};
use flowreview::trace::Tree;
use serde_json::json;

const FLOW: &str = "\
context: shop
title: Shop
language: ja
entries:
  list: {launch: [--shop]}
states:
  list:
    title: List
    identify:
      all: [{id: cart}]
      none: [{role: button, label: 閉じる}]
  detail:
    title: Detail
    identify:
      all: [{role: button, label: 閉じる}]
      any: [{id: buy}, {id: soldOut}]
  sidebar:
    title: Sidebar
    only: {platform: macos}
    identify:
      all: [{id: cart}]
  checkout:
    title: Checkout
    identify:
      all: [{id: pay, hittable: true}]
  overlap:
    title: Overlap
    identify:
      all: [{id: coupon}]
transitions:
  - {from: list, to: detail, name: Open item, do: [{tap: item}]}
  - {from: detail, to: list, name: Close item, do: [{tap: {role: button, label: 閉じる}}]}
  - {from: detail, to: checkout, name: Buy, do: [{tap: buy}]}
  - {from: list, to: overlap, name: Coupon, do: [{tap: coupon}]}
  - {from: list, to: sidebar, name: Show sidebar, do: []}
";

fn tree(children: &str, probes: &str) -> Tree {
    serde_json::from_str(&format!(
        r#"{{"root": {{"role": "application", "label": "Shop", "enabled": true, "selected": false,
            "frame": {{"x": 0, "y": 0, "width": 402, "height": 874}}, "children": [{children}]}},
            "probes": [{probes}]}}"#
    ))
    .unwrap()
}

fn element(role: &str, id: &str, label: &str) -> String {
    let id = if id.is_empty() {
        "null".to_owned()
    } else {
        format!("\"{id}\"")
    };
    format!(
        r#"{{"role": "{role}", "id": {id}, "label": "{label}", "enabled": true, "selected": false,
            "frame": {{"x": 0, "y": 0, "width": 44, "height": 44}}}}"#
    )
}

fn state(text: &str) -> StateRef {
    StateRef::parse(text).unwrap()
}

fn scope(spec: &Spec, profile_id: &str) -> ClassificationScope {
    let profile = profile(spec, profile_id);
    let plan = plan(spec, &[context(spec, "shop")], profile).unwrap();
    ClassificationScope::for_path(spec, profile, &plan.paths[0]).unwrap()
}

#[test]
fn names_the_one_state_whose_identify_holds() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
    let scope = scope(&spec, "phone");
    let list = tree(&element("button", "cart", "カート"), "");
    let detail = tree(
        &[
            element("button", "", "閉じる"),
            element("button", "soldOut", "売り切れ"),
        ]
        .join(","),
        "",
    );
    assert_eq!(
        classify(&spec, &scope, &list),
        Classification::Known {
            state: state("shop/list")
        }
    );
    assert_eq!(
        classify(&spec, &scope, &detail),
        Classification::Known {
            state: state("shop/detail")
        }
    );
}

#[test]
fn a_none_matcher_rules_a_state_out() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
    let both = tree(
        &[
            element("button", "cart", "カート"),
            element("button", "", "閉じる"),
            element("button", "buy", "購入"),
        ]
        .join(","),
        "",
    );
    assert_eq!(
        classify(&spec, &scope(&spec, "phone"), &both),
        Classification::Known {
            state: state("shop/detail")
        }
    );
}

#[test]
fn an_unknown_screen_carries_the_role_and_id_pairs() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
    let settings = tree(
        &[
            element("switch", "notifications", "通知"),
            element("staticText", "", "設定"),
            element("button", "", "閉じる"),
        ]
        .join(","),
        "",
    );
    let classification = classify(&spec, &scope(&spec, "phone"), &settings);
    let pairs = match &classification {
        Classification::Unknown { fingerprint } => fingerprint.pairs().collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    assert_eq!(
        pairs,
        vec![(Role::Switch, "notifications")],
        "{classification:?}"
    );
}

#[test]
fn lists_every_state_that_holds_when_several_do() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
    let both = tree(
        &[
            element("button", "cart", "カート"),
            element("button", "coupon", "クーポン"),
        ]
        .join(","),
        "",
    );
    assert_eq!(
        classify(&spec, &scope(&spec, "phone"), &both),
        Classification::Ambiguous {
            states: vec![state("shop/list"), state("shop/overlap")]
        }
    );
}

#[test]
fn ignores_states_the_profile_leaves_out() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
    let list = tree(&element("button", "cart", "カート"), "");
    assert_eq!(
        classify(&spec, &scope(&spec, "mac"), &list),
        Classification::Ambiguous {
            states: vec![state("shop/list"), state("shop/sidebar")]
        }
    );
    assert_eq!(
        classify(&spec, &scope(&spec, "phone"), &list),
        Classification::Known {
            state: state("shop/list")
        }
    );
}

#[test]
fn reads_hittable_from_the_recorded_probes() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
    let scope = scope(&spec, "phone");
    let pay = element("button", "pay", "支払う");
    let covered = tree(
        &pay,
        r#"{"matcher": {"id": "pay", "hittable": true}, "matched": 1, "hittable": 0}"#,
    );
    let reachable = tree(
        &pay,
        r#"{"matcher": {"id": "pay", "hittable": true}, "matched": 1, "hittable": 1}"#,
    );
    let unprobed = tree(&pay, "");
    assert!(matches!(
        classify(&spec, &scope, &covered),
        Classification::Unknown { .. }
    ));
    assert_eq!(
        classify(&spec, &scope, &reachable),
        Classification::Known {
            state: state("shop/checkout")
        }
    );
    assert!(matches!(
        classify(&spec, &scope, &unprobed),
        Classification::Unknown { .. }
    ));
}

#[test]
fn string_matchers_are_literal_and_case_sensitive_in_every_field() {
    for field in ["id", "label", "value"] {
        for (pattern, matching, different) in [
            (json!("A.*é"), "A.*é", "A.*é suffix"),
            (
                json!({"contains": "A.*é"}),
                "before A.*é after",
                "before Axé after",
            ),
            (json!({"prefix": "A.*é"}), "A.*é suffix", "before A.*é"),
        ] {
            let matcher: Matcher =
                serde_json::from_value(json!({"role": "button", (field): pattern})).unwrap();
            let candidate = |text: Option<&str>| {
                let mut tree = tree(&element("button", "", ""), "");
                let child = &mut tree.root.children[0];
                match field {
                    "id" => child.id = text.map(str::to_owned),
                    "label" => child.label = text.unwrap_or_default().to_owned(),
                    "value" => child.value = text.map(str::to_owned),
                    _ => unreachable!(),
                }
                tree
            };
            assert!(
                matches(&matcher, &candidate(Some(matching))),
                "{field}: {pattern}"
            );
            for bad in [
                different,
                &matching.replace('A', "a"),
                &matching.replace('é', "e\u{301}"),
            ] {
                assert!(
                    !matches(&matcher, &candidate(Some(bad))),
                    "{field}: {pattern} matched {bad:?}"
                );
            }
            assert!(!matches(&matcher, &candidate(None)), "{field}: {pattern}");
        }
    }
}

#[test]
fn selection_filters_the_same_element_in_both_directions() {
    let mut snapshot = tree(
        &[
            element("button", "tab-library", ""),
            element("button", "other", ""),
        ]
        .join(","),
        "",
    );
    snapshot.root.children[0].selected = true;
    for selected in [true, false] {
        let matcher: Matcher = serde_json::from_value(json!({
            "id": {"prefix": "tab-"},
            "selected": selected
        }))
        .unwrap();
        assert_eq!(matches(&matcher, &snapshot), selected);
    }
}

#[test]
fn recorded_probes_distinguish_pattern_and_selection() {
    let matcher: Matcher = serde_json::from_value(json!({
        "id": {"prefix": "tab-"}, "selected": true, "hittable": true
    }))
    .unwrap();
    let mut snapshot = tree(
        &element("button", "tab-library", ""),
        r#"{"matcher": {"id": {"contains": "tab-"}, "selected": true, "hittable": true}, "matched": 1, "hittable": 1},
           {"matcher": {"id": {"prefix": "tab-"}, "selected": false, "hittable": true}, "matched": 1, "hittable": 1},
           {"matcher": {"id": {"prefix": "tab-"}, "selected": true, "hittable": true}, "matched": 1, "hittable": 0}"#,
    );
    assert!(!matches(&matcher, &snapshot));
    snapshot.probes[2].hittable = 1;
    assert!(matches(&matcher, &snapshot));
}
