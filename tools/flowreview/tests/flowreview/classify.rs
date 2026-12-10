use crate::support::{Flows, profile};
use flowreview::classify::{Classification, classify};
use flowreview::model::{Role, StateRef};
use flowreview::trace::Tree;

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

#[test]
fn names_the_one_state_whose_identify_holds() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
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
        classify(&spec, profile(&spec, "phone"), &list),
        Classification::Known {
            state: state("shop/list")
        }
    );
    assert_eq!(
        classify(&spec, profile(&spec, "phone"), &detail),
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
        classify(&spec, profile(&spec, "phone"), &both),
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
    let classification = classify(&spec, profile(&spec, "phone"), &settings);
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
        classify(&spec, profile(&spec, "phone"), &both),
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
        classify(&spec, profile(&spec, "mac"), &list),
        Classification::Ambiguous {
            states: vec![state("shop/list"), state("shop/sidebar")]
        }
    );
    assert_eq!(
        classify(&spec, profile(&spec, "phone"), &list),
        Classification::Known {
            state: state("shop/list")
        }
    );
}

#[test]
fn reads_hittable_from_the_recorded_probes() {
    let flows = Flows::with(&[("shop.yaml", FLOW)]);
    let spec = flows.load();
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
        classify(&spec, profile(&spec, "phone"), &covered),
        Classification::Unknown { .. }
    ));
    assert_eq!(
        classify(&spec, profile(&spec, "phone"), &reachable),
        Classification::Known {
            state: state("shop/checkout")
        }
    );
    assert!(matches!(
        classify(&spec, profile(&spec, "phone"), &unprobed),
        Classification::Unknown { .. }
    ));
}
