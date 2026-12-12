use crate::support::{Flows, context, id, profile, profiles_with_tolerance};
use flowreview::diagnostic::{Diagnostic, Problem};
use flowreview::model::{
    Context, ContextId, EdgeKey, Matcher, MatcherFields, ProfileId, Spec, StateRef, StringMatcher,
};
use flowreview::plan::{Plan, plan};
use serde_json::json;
use std::collections::BTreeSet;

const SHOP: &str = "\
context: shop
title: Shop
entries:
  home: {launch: [--seed]}
states:
  home: {title: Home, identify: {all: [{id: home}]}}
  list: {title: List, identify: {all: [{id: list}]}}
  item: {title: Item, identify: {all: [{id: item}]}}
  cart: {title: Cart, identify: {all: [{id: cart}]}}
transitions:
  - {from: home, to: list, name: Browse, do: [{tap: browse}]}
  - {from: list, to: item, name: Open item, do: [{tap: item-1}]}
  - {from: item, to: list, name: Back to list, do: [{back: true}]}
  - {from: item, to: cart, name: Add to cart, do: [{tap: add}]}
  - {from: home, to: cart, name: Open cart, do: [{tap: cart}]}
  - {from: cart, to: home, name: Close cart, do: [{tap: close}]}
  - {from: cart, to: account/sign-in, name: Check out, do: [{tap: checkout}]}
";

const ACCOUNT: &str = "\
context: account
title: Account
entries:
  sign-in: {via: shop/cart}
states:
  sign-in: {title: Sign in, identify: {all: [{id: signIn}]}}
  done: {title: Done, identify: {all: [{id: done}]}}
transitions:
  - {from: sign-in, to: done, name: Sign in, do: [{tap: submit}]}
  - {from: done, to: shop/home, name: Finish, do: [{tap: finish}]}
";

fn shop() -> Flows {
    Flows::with(&[("shop.yaml", SHOP), ("account.yaml", ACCOUNT)])
}

#[test]
fn screenshot_tolerance_does_not_change_the_plan_digest() {
    let flows = shop();
    let digest = flows.plan_digest("phone", None);
    std::fs::write(flows.file("profiles.yaml"), profiles_with_tolerance("2")).unwrap();
    assert_eq!(flows.plan_digest("phone", None), digest);
}

#[test]
fn plan_carries_forbid_for_launch_and_step_targets() {
    let shop = SHOP
        .replace("id: home}]}", "id: home}]}, forbid: [privateName]")
        .replace("id: cart}]}", "id: cart}]}, forbid: [{role: image}]");
    let flows = Flows::with(&[("shop.yaml", &shop), ("account.yaml", ACCOUNT)]);
    let plan = plan_for(&flows.load(), "shop", "phone");
    let json = serde_json::to_value(plan).unwrap();
    let paths = json["paths"].as_array().unwrap();
    for path in paths {
        assert_eq!(path["forbid"], json!([{"id": "privateName"}]));
    }
    assert!(paths[0]["steps"][0].get("forbid").is_none());
    assert_eq!(paths[2]["steps"][0]["forbid"], json!([{"role": "image"}]));
    assert_eq!(
        paths[2]["steps"][1]["forbid"],
        json!([{"id": "privateName"}])
    );
    assert_eq!(json["probes"], json!([]));
}

#[test]
fn plan_carries_wait_checks_and_omits_empty_lists() {
    let render = |actions| {
        let shop = SHOP.replace("{tap: browse}", actions);
        let flows = Flows::with(&[("shop.yaml", &shop), ("account.yaml", ACCOUNT)]);
        flowreview::plan::render(&plan_for(&flows.load(), "shop", "phone")).unwrap()
    };
    let plain = render("{wait: list}");
    assert_eq!(render("{wait: list, forbid: [], expect: []}"), plain);
    let plain: serde_json::Value = serde_json::from_slice(&plain).unwrap();
    assert_eq!(
        plain["paths"][0]["steps"][0]["actions"][0],
        json!({"kind": "wait", "target": {"id": "list"}, "present": true})
    );
    let checked = render("{wait: list, forbid: [stale], expect: [{id: share, enabled: true}]}");
    let checked: serde_json::Value = serde_json::from_slice(&checked).unwrap();
    assert_eq!(checked["version"], 1);
    assert_eq!(
        checked["paths"][0]["steps"][0]["actions"][0],
        json!({
            "kind": "wait", "target": {"id": "list"}, "present": true,
            "forbid": [{"id": "stale"}], "expect": [{"id": "share", "enabled": true}]
        })
    );
}

fn plan_for(spec: &Spec, context_id: &str, profile_id: &str) -> Plan {
    plan(
        spec,
        &[context(spec, context_id)],
        profile(spec, profile_id),
    )
    .unwrap()
}

fn plan_errors(spec: &Spec, context_id: &str, profile_id: &str) -> Vec<Diagnostic> {
    plan(
        spec,
        &[context(spec, context_id)],
        profile(spec, profile_id),
    )
    .unwrap_err()
}

fn every_context(spec: &Spec) -> Vec<&Context> {
    spec.contexts.values().collect()
}

fn path(id: &str, steps: &[&str]) -> (String, Vec<String>) {
    (id.to_owned(), steps.iter().map(|&s| s.to_owned()).collect())
}

fn names(plan: &Plan) -> Vec<(String, Vec<String>)> {
    plan.paths
        .iter()
        .map(|path| {
            (
                path.id.clone(),
                path.steps
                    .iter()
                    .map(|step| step.edge.name.clone())
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn plans_shortest_maximal_paths_in_declaration_order() {
    let flows = shop();
    let plan = plan_for(&flows.load(), "shop", "phone");
    assert_eq!(
        names(&plan),
        vec![
            path("p01", &["Browse", "Open item", "Back to list"]),
            path("p02", &["Browse", "Open item", "Add to cart"]),
            path("p03", &["Open cart", "Close cart"]),
            path("p04", &["Open cart", "Check out"]),
        ]
    );
}

#[test]
fn plans_every_context_at_once_without_a_prefix_of_another_contexts_path() {
    let flows = shop();
    let spec = flows.load();
    let plan = plan(&spec, &every_context(&spec), profile(&spec, "phone")).unwrap();
    assert_eq!(
        plan.contexts,
        vec![
            ContextId::parse("account").unwrap(),
            ContextId::parse("shop").unwrap()
        ]
    );
    assert_eq!(
        names(&plan),
        vec![
            path("p01", &["Browse", "Open item", "Back to list"]),
            path("p02", &["Browse", "Open item", "Add to cart"]),
            path("p03", &["Open cart", "Close cart"]),
            path("p04", &["Open cart", "Check out", "Sign in", "Finish"]),
        ]
    );
}

#[test]
fn reports_each_contexts_errors_in_a_plan_of_every_context() {
    let shop = SHOP
        .replace("{from: cart, to: home", "{from: island, to: home")
        .replace(
            "transitions:",
            "  island: {title: Island, identify: {all: [{id: island}]}}\ntransitions:",
        );
    let account = ACCOUNT.replace("{via: shop/cart}", "{via: shop/list}");
    let flows = Flows::with(&[("shop.yaml", &shop), ("account.yaml", &account)]);
    let spec = flows.load();
    let phone = ProfileId::parse("phone").unwrap();
    let no_bridge = Problem::NoBridge {
        profile: phone.clone(),
        entry: StateRef::parse("account/sign-in").unwrap(),
        via: StateRef::parse("shop/list").unwrap(),
    };
    let unreachable = Problem::Unreachable {
        profile: phone,
        transition: EdgeKey {
            from: StateRef::parse("shop/island").unwrap(),
            name: "Close cart".into(),
            to: StateRef::parse("shop/home").unwrap(),
        },
    };
    assert_eq!(
        plan(&spec, &every_context(&spec), profile(&spec, "phone")).unwrap_err(),
        vec![
            flows.error_at("account.yaml", &account, "{via: shop/list}", no_bridge),
            flows.error_at("shop.yaml", &shop, "{from: island", unreachable),
        ]
    );
}

#[test]
fn covers_every_transition_with_paths_that_are_not_prefixes() {
    let flows = shop();
    let spec = flows.load();
    let every: &[&str] = &["account", "shop"];
    for (context_ids, profile_id) in [
        (&["shop"][..], "phone"),
        (&["account"], "phone"),
        (&["shop"], "mac"),
        (every, "phone"),
        (every, "mac"),
    ] {
        let contexts: Vec<&Context> = context_ids.iter().map(|id| context(&spec, id)).collect();
        let plan = plan(&spec, &contexts, profile(&spec, profile_id)).unwrap();
        let declared: BTreeSet<&EdgeKey> = contexts
            .iter()
            .flat_map(|c| &c.transitions)
            .map(|t| &t.key)
            .collect();
        let walked: BTreeSet<&EdgeKey> = plan
            .paths
            .iter()
            .flat_map(|p| &p.steps)
            .map(|s| &s.edge)
            .collect();
        assert!(
            declared.is_subset(&walked),
            "{context_ids:?} on {profile_id} misses a transition"
        );
        let keys: Vec<Vec<&EdgeKey>> = plan
            .paths
            .iter()
            .map(|p| p.steps.iter().map(|s| &s.edge).collect())
            .collect();
        for (i, a) in keys.iter().enumerate() {
            for (j, b) in keys.iter().enumerate() {
                assert!(
                    i == j || !b.starts_with(a),
                    "path {i} is a prefix of path {j}"
                );
            }
        }
        let ends: BTreeSet<&EdgeKey> = keys.iter().filter_map(|k| k.last().copied()).collect();
        assert_eq!(
            ends.len(),
            keys.len(),
            "two paths end in the same transition"
        );
    }
}

#[test]
fn walks_the_other_context_for_a_via_entry() {
    let flows = shop();
    let plan = plan_for(&flows.load(), "account", "phone");
    assert_eq!(
        names(&plan),
        vec![(
            "p01".to_owned(),
            vec![
                "Open cart".to_owned(),
                "Check out".to_owned(),
                "Sign in".to_owned(),
                "Finish".to_owned(),
            ]
        )]
    );
    let path = &plan.paths[0];
    assert_eq!(path.entry, StateRef::parse("shop/home").unwrap());
    assert_eq!(
        path.launch,
        vec!["--seed".to_owned(), "--large-text".to_owned()]
    );
    assert_eq!(path.arrive.all(), &[id("home")]);
    assert_eq!(path.steps[2].arrive.all(), &[id("done")]);
}

#[test]
fn produces_the_same_plan_on_every_run() {
    let flows = shop();
    let spec = flows.load();
    let first = serde_json::to_string(&plan_for(&spec, "shop", "phone")).unwrap();
    let again = serde_json::to_string(&plan_for(&flows.load(), "shop", "phone")).unwrap();
    assert_eq!(first, again);
}

#[test]
fn keeps_only_the_parts_a_profile_admits() {
    let app = "\
context: app
title: App
entries:
  a: {launch: []}
states:
  a: {title: A, identify: {all: [{id: a}]}}
  b: {title: B, identify: {all: [{id: b}]}, only: {platform: macos}}
  c: {title: C, identify: {all: [{id: c}]}}
transitions:
  - {from: a, to: b, name: To B, do: [{tap: b}]}
  - {from: a, to: c, name: To C on iOS, do: [{tap: c}], except: {platform: macos}}
  - {from: a, to: c, name: To C on Mac, do: [{swipe: up}], only: {platform: macos}}
";
    let flows = Flows::with(&[("app.yaml", app)]);
    let spec = flows.load();
    let steps = |profile_id| -> Vec<Vec<String>> {
        names(&plan_for(&spec, "app", profile_id))
            .into_iter()
            .map(|(_, s)| s)
            .collect()
    };
    assert_eq!(steps("phone"), vec![vec!["To C on iOS".to_owned()]]);
    assert_eq!(
        steps("mac"),
        vec![vec!["To B".to_owned()], vec!["To C on Mac".to_owned()]]
    );
}

#[test]
fn collects_hittable_matchers_as_probes() {
    let app = "\
context: app
title: App
entries:
  a: {launch: []}
states:
  a: {title: A, identify: {all: [{id: a, hittable: true}, {id: plain}]}, expect: [{id: z, hittable: false}]}
  b: {title: B, identify: {all: [{id: a, hittable: true}]}}
  c: {title: C, identify: {all: [{id: mac, hittable: true}]}, only: {platform: macos}}
transitions:
  - {from: a, to: b, name: To B, do: [{tap: {id: action, hittable: true}}]}
";
    let flows = Flows::with(&[("app.yaml", app)]);
    let plan = plan_for(&flows.load(), "app", "phone");
    let probe = |id: &str, hittable| {
        Matcher::try_from(MatcherFields {
            id: Some(StringMatcher::Exact(id.into())),
            hittable: Some(hittable),
            ..MatcherFields::default()
        })
        .unwrap()
    };
    assert_eq!(plan.probes, vec![probe("a", true), probe("z", false)]);
}

#[test]
fn rejects_a_transition_that_no_entry_reaches() {
    let shop = SHOP
        .replace("{from: cart, to: home", "{from: island, to: home")
        .replace(
            "transitions:",
            "  island: {title: Island, identify: {all: [{id: island}]}}\ntransitions:",
        );
    let flows = Flows::with(&[("shop.yaml", &shop), ("account.yaml", ACCOUNT)]);
    let spec = flows.load();
    let key = EdgeKey {
        from: StateRef::parse("shop/island").unwrap(),
        name: "Close cart".into(),
        to: StateRef::parse("shop/home").unwrap(),
    };
    let problem = Problem::Unreachable {
        profile: ProfileId::parse("phone").unwrap(),
        transition: key,
    };
    assert_eq!(
        plan_errors(&spec, "shop", "phone"),
        vec![flows.error_at("shop.yaml", &shop, "{from: island", problem)]
    );
}

#[test]
fn rejects_a_via_entry_without_a_bridge() {
    let account = ACCOUNT.replace("{via: shop/cart}", "{via: shop/list}");
    let flows = Flows::with(&[("shop.yaml", SHOP), ("account.yaml", &account)]);
    let spec = flows.load();
    let problem = Problem::NoBridge {
        profile: ProfileId::parse("phone").unwrap(),
        entry: StateRef::parse("account/sign-in").unwrap(),
        via: StateRef::parse("shop/list").unwrap(),
    };
    assert_eq!(
        plan_errors(&spec, "account", "phone"),
        vec![flows.error_at("account.yaml", &account, "{via: shop/list}", problem)]
    );
}

#[test]
fn rejects_via_entries_that_form_a_cycle() {
    let shop = SHOP.replace("home: {launch: [--seed]}", "home: {via: account/done}");
    let flows = Flows::with(&[("shop.yaml", &shop), ("account.yaml", ACCOUNT)]);
    let spec = flows.load();
    let problem = Problem::ViaCycle {
        entry: StateRef::parse("shop/home").unwrap(),
    };
    let errors = plan_errors(&spec, "account", "phone");
    assert!(
        errors.contains(&flows.error_at("shop.yaml", &shop, "{via: account/done}", problem)),
        "{errors:?}"
    );
}

#[test]
fn rejects_labels_in_another_language_than_the_profile() {
    let profiles = crate::support::PROFILES.replace(
        "language: ja, region: JP, text_size: L",
        "language: en, region: US, text_size: L",
    );
    let app = "\
context: app
title: App
language: ja
entries:
  a: {launch: []}
states:
  a: {title: A, identify: {all: [{role: button, label: 写真を編集}]}}
transitions:
  - {from: a, to: a, name: Stay, do: [{tap: stay}]}
";
    let flows = Flows::with(&[("app.yaml", app), ("profiles.yaml", &profiles)]);
    let spec = flows.load();
    let problem = Problem::LanguageMismatch {
        language: "ja".into(),
        profile: ProfileId::parse("mac").unwrap(),
        app_language: "en".into(),
    };
    assert_eq!(
        plan_errors(&spec, "app", "mac"),
        vec![Diagnostic {
            file: flows.file("app.yaml"),
            position: None,
            problem
        }]
    );
    assert_eq!(plan_for(&spec, "app", "phone").paths.len(), 1);
}

#[test]
fn writes_plain_json_for_the_runner() {
    let app = "\
context: app
title: App
entries:
  a: {launch: [--fixture]}
states:
  a: {title: A, identify: {all: [{id: a}], none: [{role: sheet}]}}
  b: {title: B, identify: {any: [{id: b, enabled: true}]}}
transitions:
  - {from: a, to: b, name: Go, do: [{type: field, text: '0042', secure: true}, {swipe: up, on: list}, {back: true}, {wait: b, present: false}]}
";
    let flows = Flows::with(&[("app.yaml", app)]);
    let plan = plan_for(&flows.load(), "app", "mac");
    assert_eq!(
        serde_json::to_value(&plan).unwrap(),
        json!({
            "version": 1,
            "contexts": ["app"],
            "profile": {
                "id": "mac", "platform": "macos", "language": "ja", "region": "JP",
                "text_size": "L", "appearance": "light", "launch": [], "mask": []
            },
            "toolchain": {"xcode": "27.2", "runtime": "iOS-27-2", "device": "iPhone-17-Pro"},
            "probes": [],
            "paths": [{
                "id": "p01",
                "entry": "app/a",
                "launch": ["--fixture"],
                "arrive": {"all": [{"id": "a"}], "any": [], "none": [{"role": "sheet"}]},
                "steps": [{
                    "edge": {"from": "app/a", "name": "Go", "to": "app/b"},
                    "actions": [
                        {"kind": "type", "target": {"id": "field"}, "text": "0042", "secure": true},
                        {"kind": "swipe", "direction": "up", "on": {"id": "list"}},
                        {"kind": "back"},
                        {"kind": "wait", "target": {"id": "b"}, "present": false}
                    ],
                    "arrive": {"all": [], "any": [{"id": "b", "enabled": true}], "none": []}
                }]
            }]
        })
    );
}

#[test]
fn round_trips_plan_matchers() {
    let app = "\
context: app
title: App
language: ja
entries:
  a: {launch: []}
states:
  a:
    title: A
    identify: {all: [{id: {prefix: appleVisibilityInspect-}, selected: true, hittable: true}]}
    expect: [{id: {prefix: appleVisibilityInspect-}, selected: true, hittable: true}]
  b:
    title: B
    identify: {all: [{label: {contains: 保存}, selected: false}]}
transitions:
  - from: a
    to: b
    name: Go
    do:
      - {tap: {id: {prefix: appleVisibilityInspect-}, selected: true}}
      - {type: {role: textField, value: {prefix: 0042}}, text: test}
      - {swipe: up, on: {label: {contains: 保存}}}
      - {wait: {id: spinner, value: {contains: loading}, selected: false}, present: false}
";
    let flows = Flows::with(&[("app.yaml", app)]);
    let plan = plan_for(&flows.load(), "app", "phone");
    let bytes = flowreview::plan::render(&plan).unwrap();
    let wire: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let probe =
        json!({"id": {"prefix": "appleVisibilityInspect-"}, "selected": true, "hittable": true});
    let arrival = json!({"label": {"contains": "保存"}, "selected": false});
    let actions = json!([
        {"kind": "tap", "target": {"id": {"prefix": "appleVisibilityInspect-"}, "selected": true}},
        {"kind": "type", "target": {"role": "textField", "value": {"prefix": "0042"}}, "text": "test", "secure": false},
        {"kind": "swipe", "direction": "up", "on": {"label": {"contains": "保存"}}},
        {"kind": "wait", "target": {"id": "spinner", "value": {"contains": "loading"}, "selected": false}, "present": false}
    ]);
    let path = &wire["paths"][0];
    let step = &path["steps"][0];
    assert_eq!(wire["probes"], json!([probe]));
    assert_eq!(path["arrive"]["all"], json!([probe]));
    assert_eq!(step["arrive"]["all"], json!([arrival]));
    assert_eq!(step["actions"], actions);

    for value in [
        &wire["probes"][0],
        &path["arrive"]["all"][0],
        &step["arrive"]["all"][0],
        &step["actions"][0]["target"],
        &step["actions"][1]["target"],
        &step["actions"][2]["on"],
        &step["actions"][3]["target"],
    ] {
        let bytes = serde_json::to_vec(value).unwrap();
        let decoded: Matcher = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_value(&decoded).unwrap(), *value);
    }
}
