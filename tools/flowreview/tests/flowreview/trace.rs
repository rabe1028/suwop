use crate::support::id;
use flowreview::model::{Role, StateRef};
use flowreview::trace::{Reach, ReachTactic, Rect, Snapshot, StepOutcome, Trace, Tree};

const TRACE: &str = r#"{
  "version": 1,
  "plan_digest": "9f2c0a",
  "provenance": {
    "app_sha": "461b86a",
    "runner_sha": "461b86a",
    "toolchain": {"xcode": "27.2", "runtime": "iOS-27-2", "device": "iPhone-17-Pro"},
    "profile": "iphone-ax3-ja"
  },
  "paths": [{
    "id": "p01",
    "entry": "library/gallery",
    "launch": {"outcome": {"kind": "arrived"}, "snapshot": {"shot": "shots/p01-0.png", "tree": "trees/p01-0.json"}},
    "steps": [
      {
        "edge": {"from": "library/gallery", "name": "Open video", "to": "library/viewer"},
        "reach": [{"action": 0, "tactic": "scroll"}],
        "arrival": {"outcome": {"kind": "arrived"}, "snapshot": {"shot": "shots/p01-1.png", "tree": "trees/p01-1.json"}}
      },
      {
        "edge": {"from": "library/viewer", "name": "Open edit menu", "to": "library/menu"},
        "reach": [],
        "arrival": {"outcome": {"kind": "action_failed", "action": 0, "message": "no hittable element"}, "snapshot": null}
      },
      {
        "edge": {"from": "library/menu", "name": "Verify with PIN", "to": "immich-pin/credentials"},
        "reach": [],
        "arrival": {"outcome": {"kind": "not_run"}}
      }
    ]
  }]
}"#;

#[test]
fn reads_a_runner_trace() {
    let trace: Trace = serde_json::from_str(TRACE).unwrap();
    assert_eq!(trace.provenance.toolchain.device, "iPhone-17-Pro");
    let path = &trace.paths[0];
    assert_eq!(path.entry, StateRef::parse("library/gallery").unwrap());
    assert_eq!(path.launch.outcome, StepOutcome::Arrived);
    assert_eq!(
        path.steps[0].reach,
        vec![Reach {
            action: 0,
            tactic: ReachTactic::Scroll
        }]
    );
    assert_eq!(
        path.steps[0].arrival.snapshot,
        Some(Snapshot {
            shot: "shots/p01-1.png".into(),
            tree: "trees/p01-1.json".into(),
            settled: true,
        })
    );
    assert_eq!(
        path.steps[1].arrival.outcome,
        StepOutcome::ActionFailed {
            action: 0,
            message: "no hittable element".into()
        }
    );
    assert_eq!(path.steps[2].arrival.outcome, StepOutcome::NotRun);
    assert_eq!(path.steps[2].arrival.snapshot, None);
}

#[test]
fn reads_a_tree_snapshot() {
    let tree: Tree = serde_json::from_str(
        r#"{
          "root": {
            "role": "application", "id": null, "label": "Suwop", "enabled": true, "selected": false,
            "frame": {"x": 0, "y": 0, "width": 402, "height": 874},
            "children": [{
              "role": "button", "id": "closeImmichLocked", "label": "閉じる", "value": null,
              "enabled": true, "selected": false, "frame": {"x": 16, "y": 60, "width": 44, "height": 44}
            }]
          },
          "probes": [{"matcher": {"id": "closeImmichLocked", "hittable": true}, "matched": 1, "hittable": 1}]
        }"#,
    )
    .unwrap();
    let button = &tree.root.children[0];
    assert_eq!(button.role, Role::Button);
    assert_eq!(button.id.as_deref(), Some("closeImmichLocked"));
    assert_eq!(
        button.frame,
        Rect {
            x: 16.0,
            y: 60.0,
            width: 44.0,
            height: 44.0
        }
    );
    assert_eq!(button.children, Vec::new());
    assert_eq!(tree.probes[0].matcher.id(), id("closeImmichLocked").id());
    assert_eq!(tree.probes[0].matcher.hittable(), Some(true));
}

#[test]
fn rejects_a_probe_matcher_without_id_role_or_label() {
    let error = serde_json::from_str::<Tree>(
        r#"{
          "root": {"role": "application", "label": "", "enabled": true, "selected": false,
                   "frame": {"x": 0, "y": 0, "width": 1, "height": 1}},
          "probes": [{"matcher": {"hittable": true}, "matched": 0, "hittable": 0}]
        }"#,
    )
    .unwrap_err();
    assert!(error.to_string().contains("id, role and label"), "{error}");
}
