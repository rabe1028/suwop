use crate::support::{Flows, context, id, labelled, locate, profile, profiles_with_tolerance};
use flowreview::diagnostic::{ActionProblem, Diagnostic, Problem};
use flowreview::model::{
    Action, ContextId, Direction, EdgeKey, EntryRoute, IdKind, InvalidId, Matcher, MatcherFields,
    PixelRect, ProfileId, Role, StateId, StateRef, StringMatcher, TraitKey,
};
use serde_json::json;

fn state(text: &str) -> StateRef {
    StateRef::parse(text).unwrap()
}

const EVERY_ACTION: &str = "\
context: home
title: Home
language: ja
entries:
  start: {launch: []}
states:
  start: {title: Start, identify: {all: [{id: startScreen}]}}
transitions:
  - from: start
    to: start
    name: Every action
    do:
      - {tap: plainId}
      - {tap: {role: button, label: 写真を編集}}
      - {type: email, text: fixture@example.invalid}
      - {type: pin, text: 135790, secure: true}
      - {swipe: up}
      - {swipe: left, on: {role: scrollView}}
      - {back: true}
      - {wait: spinner}
      - {wait: spinner, present: false}
";

#[test]
fn reads_every_action_form() {
    let flows = Flows::with(&[("home.yaml", EVERY_ACTION)]);
    let spec = flows.load();
    let scroll = Matcher::try_from(MatcherFields {
        role: Some(Role::ScrollView),
        ..MatcherFields::default()
    })
    .unwrap();
    assert_eq!(
        context(&spec, "home").transitions[0].actions,
        vec![
            Action::Tap {
                target: id("plainId")
            },
            Action::Tap {
                target: labelled(Role::Button, "写真を編集")
            },
            Action::Type {
                target: id("email"),
                text: "fixture@example.invalid".into(),
                secure: false
            },
            Action::Type {
                target: id("pin"),
                text: "135790".into(),
                secure: true
            },
            Action::Swipe {
                direction: Direction::Up,
                on: None
            },
            Action::Swipe {
                direction: Direction::Left,
                on: Some(scroll)
            },
            Action::Back,
            Action::Wait {
                target: id("spinner"),
                present: true,
                forbid: vec![],
                expect: vec![],
            },
            Action::Wait {
                target: id("spinner"),
                present: false,
                forbid: vec![],
                expect: vec![],
            },
        ]
    );
}

#[test]
fn keeps_plain_scalars_as_strings() {
    let home = "\
context: home
title: Home
language: ja
entries:
  start: {launch: [no]}
states:
  start: {title: Start, identify: {all: [{id: answer, label: no}]}}
transitions:
  - {from: start, to: start, name: Type PIN, do: [{type: pin, text: 135790}]}
";
    let flows = Flows::with(&[("home.yaml", home)]);
    let spec = flows.load();
    let home = context(&spec, "home");
    let start = &home.states[&StateId::parse("start").unwrap()];
    assert_eq!(
        start.identify.all()[0].label(),
        Some(&StringMatcher::Exact("no".into()))
    );
    assert_eq!(
        home.entries.values().next().unwrap().route,
        EntryRoute::Launch(vec!["no".into()])
    );
    assert_eq!(
        home.transitions[0].actions,
        vec![Action::Type {
            target: id("pin"),
            text: "135790".into(),
            secure: false
        }]
    );
    assert_eq!(
        profile(&spec, "phone").status_bar_time.as_deref(),
        Some("9:41")
    );
    assert_eq!(profile(&spec, "mac").mask, []);
}

#[test]
fn reads_string_forms_and_selected_flags() {
    let home = HOME
        .replace("title: Home\n", "title: Home\nlanguage: ja\n")
        .replace(
            "all: [{id: startScreen}]",
            "all: [startScreen, {id: {prefix: appleVisibilityInspect-}}, {label: {contains: 保存}}, \
             {id: 0042, label: no, value: 0x10}, {role: button, value: {prefix: 0042}, selected: false}, \
             {id: {contains: row}, selected: true}, {id: prefix}]",
        );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let spec = flows.load();
    let start = &context(&spec, "home").states[&StateId::parse("start").unwrap()];
    assert_eq!(
        serde_json::to_value(start.identify.all()).unwrap(),
        json!([
            {"id": "startScreen"},
            {"id": {"prefix": "appleVisibilityInspect-"}},
            {"label": {"contains": "保存"}},
            {"id": "0042", "label": "no", "value": "0x10"},
            {"role": "button", "value": {"prefix": "0042"}, "selected": false},
            {"id": {"contains": "row"}, "selected": true},
            {"id": "prefix"}
        ])
    );
}

#[test]
fn rejects_malformed_matcher_fields() {
    for field in ["id", "label", "value"] {
        for bad in [
            r#""""#,
            "{}",
            "[]",
            "{unknown: text}",
            "{contains: text, prefix: text}",
            "{prefix: text, prefix: other}",
            "{contains: ''}",
            "{prefix: ''}",
            "{contains: null}",
            "{prefix: [text]}",
        ] {
            let home = HOME.replace(
                "tap: open",
                &format!("tap: {{role: button, {field}: {bad}}}"),
            );
            let errors = Flows::with(&[("home.yaml", &home)]).errors();
            assert_eq!(errors.len(), 1, "{field}: {bad}: {errors:?}");
            assert!(errors[0].position.is_some(), "{errors:?}");
            assert!(
                matches!(&errors[0].problem, Problem::Yaml(message) if message.contains(&format!("{field}:"))),
                "{field}: {bad}: {errors:?}"
            );
        }
    }
    for (target, field) in [
        ("\"\"", "id"),
        ("{id: open, selected: maybe}", "selected"),
        ("{id: open, role: null}", "role"),
        ("{id: open, enabled: null}", "enabled"),
        ("{id: open, hittable: ~}", "hittable"),
        ("{id: open, selected: }", "selected"),
    ] {
        let home = HOME.replace("tap: open", &format!("tap: {target}"));
        let errors = Flows::with(&[("home.yaml", &home)]).errors();
        assert!(
            matches!(&errors[0].problem, Problem::Yaml(message) if message.contains(&format!("{field}:"))),
            "{errors:?}"
        );
    }
}

#[test]
fn reads_a_screenshot_mask_and_rejects_a_misspelled_side() {
    let profiles = |mask: &str| {
        format!(
            "toolchain: toolchain.json\nprofiles:\n  phone: {{platform: ios, language: ja, region: JP, text_size: L, mask: [{mask}]}}\n"
        )
    };
    let good = profiles("{x: 380, y: 2576, width: 446, height: 30}");
    let flows = Flows::with(&[("home.yaml", HOME), ("profiles.yaml", &good)]);
    assert_eq!(
        profile(&flows.load(), "phone").mask,
        [PixelRect {
            x: 380,
            y: 2576,
            width: 446,
            height: 30
        }]
    );
    let bad = profiles("{x: 380, y: 2576, wdth: 446, height: 30}");
    let flows = Flows::with(&[("home.yaml", HOME), ("profiles.yaml", &bad)]);
    let errors = flows.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].position, Some(locate(&bad, "wdth")));
    assert!(matches!(&errors[0].problem, Problem::Yaml(message) if message.contains("wdth")));
}

#[test]
fn rejects_screenshot_tolerance_above_255() {
    assert_invalid_tolerance("256");
}

#[test]
fn rejects_negative_screenshot_tolerance() {
    assert_invalid_tolerance("-1");
}

fn assert_invalid_tolerance(value: &str) {
    let profiles = profiles_with_tolerance(value);
    let flows = Flows::with(&[("home.yaml", HOME), ("profiles.yaml", &profiles)]);
    let errors = flows.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].file, flows.file("profiles.yaml"));
    assert_eq!(errors[0].position, Some(locate(&profiles, value)));
    assert!(
        matches!(&errors[0].problem, Problem::Yaml(message) if message.contains("invalid u8")),
        "{errors:?}"
    );
}

const HOME: &str = "\
context: home
title: Home
entries:
  start: {launch: []}
states:
  start: {title: Start, identify: {all: [{id: startScreen}]}}
  detail: {title: Detail, identify: {all: [{id: detailScreen}]}}
transitions:
  - {from: start, to: detail, name: Open, do: [{tap: open}]}
";

#[test]
fn rejects_malformed_identifiers() {
    let other = "\
context: Other
title: Other context
entries:
  start: {launch: []}
states:
  start: {title: Start, identify: {all: [{id: startScreen}]}}
";
    let home = HOME.replace(
        "transitions:",
        "  odd state: {title: Odd, identify: {all: [{id: odd}]}}
transitions:",
    );
    let profiles = "\
toolchain: toolchain.json
profiles:
  Phone_1: {platform: ios, language: ja, region: JP, text_size: L}
";
    let flows = Flows::with(&[
        ("home.yaml", &home),
        ("other.yaml", other),
        ("profiles.yaml", profiles),
    ]);
    let invalid = |kind, text: &str| {
        Problem::InvalidId(InvalidId {
            kind,
            text: text.into(),
        })
    };
    assert_eq!(
        flows.errors(),
        vec![
            flows.error_at(
                "home.yaml",
                &home,
                "odd state",
                invalid(IdKind::State, "odd state")
            ),
            flows.error_at(
                "other.yaml",
                other,
                "Other\n",
                invalid(IdKind::Context, "Other")
            ),
            flows.error_at(
                "profiles.yaml",
                profiles,
                "Phone_1",
                invalid(IdKind::Profile, "Phone_1")
            ),
        ]
    );
}

#[test]
fn rejects_unknown_key_with_position() {
    let home = HOME.replace("{title: Start, identify:", "{title: Start, identfy:");
    let flows = Flows::with(&[("home.yaml", &home)]);
    let errors = flows.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].file, flows.file("home.yaml"));
    assert_eq!(errors[0].position, Some(locate(&home, "identfy")));
    assert!(matches!(&errors[0].problem, Problem::Yaml(message) if message.contains("identfy")));
}

#[test]
fn rejects_dangling_to() {
    let home = HOME.replace("to: detail", "to: missing");
    let flows = Flows::with(&[("home.yaml", &home)]);
    assert_eq!(
        flows.errors(),
        vec![flows.error_at(
            "home.yaml",
            &home,
            "missing",
            Problem::UnknownState(state("home/missing"))
        )]
    );
}

#[test]
fn rejects_reference_to_an_undeclared_context() {
    let home = HOME.replace("to: detail", "to: nowhere/start");
    let flows = Flows::with(&[("home.yaml", &home)]);
    let problem = Problem::UnknownContext(ContextId::parse("nowhere").unwrap());
    assert_eq!(
        flows.errors(),
        vec![flows.error_at("home.yaml", &home, "nowhere/start", problem)]
    );
}

#[test]
fn resolves_references_across_files() {
    let account = "\
context: account
title: Account
entries:
  sign-in: {via: home/detail}
states:
  sign-in: {title: Sign in, identify: {all: [{id: signIn}]}}
transitions:
  - {from: sign-in, to: home/start, name: Cancel, do: [{tap: cancel}]}
";
    let home = format!(
        "{HOME}  - {{from: detail, to: account/sign-in, name: Sign in, do: [{{tap: signIn}}]}}\n"
    );
    let flows = Flows::with(&[("home.yaml", &home), ("account.yaml", account)]);
    let spec = flows.load();
    let account = context(&spec, "account");
    assert_eq!(
        account.entries.values().next().unwrap().route,
        EntryRoute::Via(state("home/detail"))
    );
    assert_eq!(
        account.transitions[0].key,
        EdgeKey {
            from: state("account/sign-in"),
            name: "Cancel".into(),
            to: state("home/start")
        }
    );
    assert_eq!(
        context(&spec, "home").transitions[1].key.to,
        state("account/sign-in")
    );
}

#[test]
fn rejects_transition_from_another_context() {
    let account = "\
context: account
title: Account
entries:
  sign-in: {launch: []}
states:
  sign-in: {title: Sign in, identify: {all: [{id: signIn}]}}
transitions:
  - {from: home/start, to: sign-in, name: Sign in, do: [{tap: signIn}]}
";
    let flows = Flows::with(&[("home.yaml", HOME), ("account.yaml", account)]);
    let problem = Problem::ForeignFrom(state("home/start"));
    assert_eq!(
        flows.errors(),
        vec![flows.error_at("account.yaml", account, "home/start", problem)]
    );
}

#[test]
fn rejects_duplicate_transition_key() {
    let home = format!(
        "{HOME}  - {{from: start, to: detail, name: Open again, do: [{{tap: open}}]}}\n  \
         - {{from: start, to: detail, name: Open, do: [{{tap: other}}]}}\n"
    );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let key = EdgeKey {
        from: state("home/start"),
        name: "Open".into(),
        to: state("home/detail"),
    };
    let duplicate = "{from: start, to: detail, name: Open, do: [{tap: other";
    assert_eq!(
        flows.errors(),
        vec![flows.error_at(
            "home.yaml",
            &home,
            duplicate,
            Problem::DuplicateTransition(key)
        )]
    );
}

#[test]
fn rejects_context_without_entries() {
    let home = HOME.replace("entries:\n  start: {launch: []}", "entries: {}");
    let flows = Flows::with(&[("home.yaml", &home)]);
    assert_eq!(
        flows.errors(),
        vec![flows.error_at("home.yaml", &home, "{}", Problem::NoEntries)]
    );
}

#[test]
fn rejects_entry_with_launch_and_via() {
    let home = HOME.replace(
        "start: {launch: []}",
        "start: {launch: [], via: home/detail}",
    );
    let flows = Flows::with(&[("home.yaml", &home)]);
    assert_eq!(
        flows.errors(),
        vec![flows.error_at("home.yaml", &home, "{launch: [], via", Problem::EntryShape)]
    );
}

#[test]
fn rejects_empty_identify() {
    let home = HOME
        .replace("identify: {all: [{id: startScreen}]}", "identify: {}")
        .replace(
            "identify: {all: [{id: detailScreen}]}",
            "identify: {all: [], none: []}",
        );
    let flows = Flows::with(&[("home.yaml", &home)]);
    assert_eq!(
        flows.errors(),
        vec![
            flows.error_at("home.yaml", &home, "{}", Problem::EmptyIdentify),
            flows.error_at(
                "home.yaml",
                &home,
                "{all: [], none: []}",
                Problem::EmptyIdentify
            ),
        ]
    );
}

#[test]
fn rejects_matcher_without_id_role_or_label() {
    let home = HOME
        .replace(
            "{all: [{id: startScreen}]}",
            "{all: [{id: startScreen}], any: [{value: x}]}",
        )
        .replace("do: [{tap: open}]", "do: [{tap: {selected: true}}]");
    let flows = Flows::with(&[("home.yaml", &home)]);
    assert_eq!(
        flows.errors(),
        vec![
            flows.error_at("home.yaml", &home, "{value: x}", Problem::EmptyMatcher),
            flows.error_at(
                "home.yaml",
                &home,
                "{selected: true}",
                Problem::EmptyMatcher
            ),
        ]
    );
}

#[test]
fn requires_language_for_labels() {
    let home = HOME
        .replace(
            "{all: [{id: startScreen}]}",
            "{all: [{label: {contains: 写真を編集}}]}",
        )
        .replace(
            "do: [{tap: open}]",
            "do: [{tap: {role: button, label: 写真を閉じる}}]",
        );
    let flows = Flows::with(&[("home.yaml", &home)]);
    assert_eq!(
        flows.errors(),
        vec![flows.error_at(
            "home.yaml",
            &home,
            "{label: {contains: 写真を編集}}",
            Problem::LabelWithoutLanguage
        )]
    );
    let declared = Flows::with(&[(
        "home.yaml",
        &home.replace("title: Home\n", "title: Home\nlanguage: ja\n"),
    )]);
    assert_eq!(
        context(&declared.load(), "home").language.as_deref(),
        Some("ja")
    );
}

#[test]
fn rejects_traits_that_no_profile_defines() {
    let home = HOME
        .replace(
            "{title: Detail, identify",
            "{title: Detail, only: {platform: watchos}, identify",
        )
        .replace(
            "do: [{tap: open}]",
            "do: [{tap: open}], only: {platform: macos}, except: {text_size: XL}",
        );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let unknown = |key, value: &str| Problem::UnknownTrait {
        key,
        value: value.into(),
    };
    assert_eq!(
        flows.errors(),
        vec![
            flows.error_at(
                "home.yaml",
                &home,
                "watchos",
                unknown(TraitKey::Platform, "watchos")
            ),
            flows.error_at("home.yaml", &home, "XL", unknown(TraitKey::TextSize, "XL")),
        ]
    );
}

#[test]
fn rejects_missing_toolchain_file() {
    let profiles = flowreview_profiles("missing.json");
    let flows = Flows::with(&[("home.yaml", HOME), ("profiles.yaml", &profiles)]);
    let problem = Problem::MissingToolchain(flows.file("missing.json"));
    assert_eq!(
        flows.errors(),
        vec![flows.error_at("profiles.yaml", &profiles, "missing.json", problem)]
    );
}

#[test]
fn rejects_toolchain_without_device() {
    let toolchain = "{\n  \"xcode\": \"27.2\",\n  \"runtime\": \"iOS-27-2\"\n}\n";
    let flows = Flows::with(&[("home.yaml", HOME), ("toolchain.json", toolchain)]);
    let errors = flows.errors();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].file, flows.file("toolchain.json"));
    assert!(errors[0].position.is_some());
    assert!(matches!(&errors[0].problem, Problem::Json(message) if message.contains("device")));
}

#[test]
fn rejects_malformed_actions() {
    let home = HOME.replace(
        "do: [{tap: open}]",
        "do: [{text: a}, {tap: a, wait: b}, {tap: a, text: b}, {type: a}, {back: false}]",
    );
    let flows = Flows::with(&[("home.yaml", &home)]);
    let action = |problem| Problem::Action {
        transition: "Open".into(),
        problem,
    };
    assert_eq!(
        flows.errors(),
        vec![
            flows.error_at(
                "home.yaml",
                &home,
                "{text: a}",
                action(ActionProblem::NoVerb)
            ),
            flows.error_at(
                "home.yaml",
                &home,
                "{tap: a, wait",
                action(ActionProblem::ManyVerbs(vec!["tap", "wait"]))
            ),
            flows.error_at(
                "home.yaml",
                &home,
                "{tap: a, text",
                action(ActionProblem::Stray {
                    key: "text",
                    verb: "tap"
                })
            ),
            flows.error_at(
                "home.yaml",
                &home,
                "{type: a}",
                action(ActionProblem::MissingText)
            ),
            flows.error_at(
                "home.yaml",
                &home,
                "{back: false}",
                action(ActionProblem::BackFalse)
            ),
        ]
    );
}

#[test]
fn rejects_a_context_declared_twice() {
    let flows = Flows::with(&[("home.yaml", HOME), ("second.yaml", HOME)]);
    let problem = Problem::DuplicateContext {
        context: ContextId::parse("home").unwrap(),
        first: flows.file("home.yaml"),
    };
    assert_eq!(
        flows.errors(),
        vec![flows.error_at("second.yaml", HOME, "home\n", problem)]
    );
}

#[test]
fn reports_every_error_of_a_run() {
    let home = HOME
        .replace("to: detail", "to: missing")
        .replace("{tap: open}", "{tap: {value: x}}");
    let account = "\
context: account
title: Account
entries: {}
states:
  sign-in: {title: Sign in, identify: {all: [{id: signIn}]}}
";
    let profiles = "toolchain: toolchain.json\nprofiles: {}\n";
    let flows = Flows::with(&[
        ("home.yaml", &home),
        ("account.yaml", account),
        ("profiles.yaml", profiles),
    ]);
    let errors: Vec<(String, Problem)> = flows
        .errors()
        .into_iter()
        .map(|Diagnostic { file, problem, .. }| {
            (
                file.file_name().unwrap().to_string_lossy().into_owned(),
                problem,
            )
        })
        .collect();
    assert_eq!(
        errors,
        vec![
            ("account.yaml".into(), Problem::NoEntries),
            (
                "home.yaml".into(),
                Problem::UnknownState(state("home/missing"))
            ),
            ("home.yaml".into(), Problem::EmptyMatcher),
            ("profiles.yaml".into(), Problem::NoProfiles),
        ]
    );
}

#[test]
fn reads_profiles() {
    let flows = Flows::with(&[("home.yaml", HOME)]);
    let spec = flows.load();
    let phone = profile(&spec, "phone");
    assert_eq!(phone.id, ProfileId::parse("phone").unwrap());
    assert_eq!(phone.launch, vec!["--large-text".to_owned()]);
    assert_eq!(phone.trait_value(TraitKey::TextSize), "AX3");
    assert_eq!(phone.trait_value(TraitKey::Appearance), "light");
    assert_eq!(spec.toolchain.device, "iPhone-17-Pro");
}

fn flowreview_profiles(toolchain: &str) -> String {
    crate::support::PROFILES.replace("toolchain.json", toolchain)
}
