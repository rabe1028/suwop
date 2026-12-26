use super::support::{Flows, profiles_with_tolerance};
use flowreview::review::layout::{NODE_HEIGHT, NODE_WIDTH, layout};
use flowreview::review::{
    Change, Compression, Pages, Review, Status, compare, jpeg, tree_diff, write_page,
};
use flowreview::trace::Tree;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use zune_png::PngEncoder;
use zune_png::zune_core::{bit_depth::BitDepth, colorspace::ColorSpace, options::EncoderOptions};

const FLOW: &str = "
context: library
title: Library
entries: {home: {launch: []}}
states:
  home: {title: Library, identify: {all: [home]}}
  photo: {title: Photo, identify: {all: [photo]}}
transitions:
  - {from: home, to: photo, name: Open, do: []}
";

const SEMANTIC_LAUNCH: &str = "--semantic-fixture";
const FAILURE_LAUNCH: &str = "--semantic-fixture, --semantic-failure";

fn flows() -> Flows {
    Flows::with(&[("library.yaml", FLOW)])
}

fn element(id: &str, label: &str) -> Value {
    json!({"role":"button","id": id,"label":label,"enabled":true,"selected":false,
        "frame":{"x":1,"y":1,"width":1,"height":1}})
}

fn tree(root: &Value) -> Tree {
    serde_json::from_value(json!({"root":root,"probes":[]})).unwrap()
}

#[test]
fn tree_fields_and_anonymous_siblings() {
    let mut root = element("photo", "Old");
    let mut next = root.clone();
    next["label"] = "New".into();
    assert_eq!(
        tree_diff(&tree(&root), &tree(&next)),
        [Change {
            element: "photo".into(),
            field: "label",
            before: Some("Old".into()),
            after: Some("New".into())
        }]
    );
    assert_eq!(tree_diff(&tree(&root), &tree(&root)), []);
    let mut anonymous = element("", "Control");
    anonymous["id"] = Value::Null;
    root["children"] = json!([anonymous, anonymous, element("removed", "Lost")]);
    next = root.clone();
    let children = next["children"].as_array_mut().unwrap();
    children[1]["enabled"] = false.into();
    children[1]["value"] = "2".into();
    children[1]["frame"]["x"] = 2.into();
    children[2] = element("added", "Found");
    let diff = tree_diff(&tree(&root), &tree(&next));
    assert_eq!(
        diff.iter().map(|c| c.field).collect::<Vec<_>>(),
        ["value", "enabled", "added", "removed", "frame"]
    );
    assert!(
        [&diff[0], &diff[1], &diff[4]]
            .iter()
            .all(|c| c.element.ends_with("[2]"))
    );
}

fn unnamed(mut element: Value) -> Value {
    element["id"] = Value::Null;
    element
}

fn container(x: f64, y: f64, height: u32, children: Value) -> Value {
    let mut container = unnamed(element("", ""));
    container["role"] = "other".into();
    container["frame"]["x"] = x.into();
    container["frame"]["y"] = y.into();
    container["frame"]["height"] = height.into();
    container["children"] = children;
    container
}

fn gallery(children: Value) -> Tree {
    let mut root = element("gallery", "Gallery");
    root["children"] = children;
    tree(&root)
}

fn changed_fields(base: Value, head: Value) -> Vec<(String, &'static str)> {
    tree_diff(&gallery(base), &gallery(head))
        .into_iter()
        .map(|c| (c.element, c.field))
        .collect()
}

#[test]
fn tree_diff_reports_nothing_when_only_sibling_order_differs() {
    let (left, right) = (
        container(0.0, 0.0, 1, json!([])),
        container(4.0, 0.0, 1, json!([])),
    );
    let grid = |children| container(0.0, 0.0, 654, children);
    let counters = container(0.0, 62.0, 778, json!([unnamed(element("", "Counters"))]));
    let base = json!([grid(json!([left, right])), counters]);
    assert_eq!(
        changed_fields(base.clone(), json!([counters, grid(json!([right, left]))])),
        []
    );
    let negative_zero = container(0.0, -0.0, 654, json!([left, right]));
    assert_eq!(changed_fields(base, json!([counters, negative_zero])), []);
    let tab = element("photo.on.rectangle", "Library");
    assert_eq!(
        changed_fields(
            json!([grid(json!([left, right])), counters, unnamed(tab.clone())]),
            json!([counters, grid(json!([right, left])), tab])
        ),
        []
    );
}

#[test]
fn tree_diff_reports_moves_that_a_sibling_reorder_could_hide() {
    let photos = element("photos", "Photos");
    let totals = element("totals", "Totals");
    assert_eq!(
        changed_fields(
            json!([
                container(0.0, 0.0, 80, json!([photos])),
                container(0.0, 0.0, 120, json!([totals]))
            ]),
            json!([
                container(0.0, 0.0, 120, json!([photos])),
                container(0.0, 0.0, 80, json!([totals]))
            ])
        ),
        [
            ("gallery/other \"\" [1]".into(), "frame"),
            ("gallery/other \"\" [2]".into(), "frame")
        ]
    );
    let labelled =
        |height, label| container(0.0, 0.0, height, json!([unnamed(element("", label))]));
    assert_eq!(
        changed_fields(
            json!([labelled(80, "Photos"), labelled(120, "Totals")]),
            json!([labelled(130, "Photos"), labelled(120, "Totals")])
        ),
        [("gallery/other \"\" [1]".into(), "frame")]
    );
    let button = |id, y: f64| {
        let mut button = element(id, "Share");
        button["frame"]["y"] = y.into();
        button
    };
    assert_eq!(
        changed_fields(
            json!([button("a", 0.0), button("b", 100.0)]),
            json!([button("a", 100.0), button("b", 0.0)])
        ),
        [("a".into(), "frame"), ("b".into(), "frame")]
    );
    let elsewhere = container(
        0.0,
        500.0,
        1,
        json!([button("a", 500.0), button("b", 600.0)]),
    );
    assert_eq!(
        changed_fields(
            json!([button("a", 0.0), button("b", 100.0), elsewhere]),
            json!([button("a", 100.0), button("b", 0.0), elsewhere])
        ),
        [
            ("gallery/button \"Share\" [1]".into(), "frame"),
            ("gallery/button \"Share\" [2]".into(), "frame")
        ]
    );
}

#[test]
fn tree_diff_ignores_identifiers_that_come_and_go_and_reports_role_and_selection() {
    let tab = element("photo.on.rectangle", "Library");
    let mut unnamed = tab.clone();
    unnamed["id"] = Value::Null;
    let bar = |children: Value| {
        let mut bar = element("tabs", "Tabs");
        bar["children"] = children;
        tree(&bar)
    };
    assert_eq!(
        tree_diff(&bar(json!([unnamed.clone()])), &bar(json!([tab.clone()]))),
        []
    );
    let icon = element("magnifyingglass", "Search");
    assert_eq!(
        tree_diff(
            &bar(json!([icon.clone(), unnamed])),
            &bar(json!([icon, element("magnifyingglass", "Library")]))
        ),
        []
    );
    let mut text = tab.clone();
    text["role"] = "staticText".into();
    text["selected"] = true.into();
    let diff = tree_diff(&bar(json!([tab])), &bar(json!([text])));
    assert_eq!(
        diff.iter()
            .map(|c| (c.field, c.before.as_deref(), c.after.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("role", Some("button"), Some("staticText")),
            ("selected", Some("false"), Some("true"))
        ]
    );
}

#[test]
fn layout_uses_entry_distances_neighbor_order_and_back_arcs() {
    let graph = layout(
        &[0, 1, 2, 3, 4],
        &[0],
        &[
            (0, 0, 1),
            (1, 0, 2),
            (2, 1, 4),
            (3, 2, 3),
            (4, 3, 0),
            (5, 4, 4),
        ],
    );
    assert_eq!(graph.nodes[&0].rank, 0);
    assert_eq!(graph.nodes[&1].rank, 1);
    assert_eq!(graph.nodes[&2].rank, 1);
    assert_eq!(graph.nodes[&3].rank, 2);
    assert_eq!(graph.nodes[&4].rank, 2);
    assert_eq!(
        graph.nodes[&1].y < graph.nodes[&2].y,
        graph.nodes[&4].y < graph.nodes[&3].y
    );
    assert!(graph.links[..4].iter().all(|e| !e.arc));
    assert!(graph.links[4..].iter().all(|e| e.arc));
}

#[test]
fn layout_keeps_many_parallel_transitions_on_their_screens() {
    let edges: Vec<_> = (0..8).map(|i| (i, 0, 1)).collect();
    let graph = layout(&[0, 1], &[0], &edges);
    let heights: BTreeSet<_> = graph.links.iter().map(|e| e.label_y).collect();
    assert_eq!(heights.len(), 8);
    let node = &graph.nodes[&1];
    assert!(heights.iter().all(|y| (y - node.y).abs() < NODE_HEIGHT / 2));
}

#[test]
fn layout_wraps_a_long_flow_into_rows_that_stay_inside_the_graph() {
    let ids: Vec<_> = (0..14).collect();
    let edges: Vec<_> = (0..13)
        .map(|i| (i, i, i + 1))
        .chain([(13, 13, 0)])
        .collect();
    let graph = layout(&ids, &[0], &edges);
    let five = layout(&ids[..5], &[0], &edges[..4]);
    assert_eq!(graph.width, five.width);
    assert_eq!(graph.nodes[&5].x, graph.nodes[&0].x);
    assert!(graph.nodes[&5].y - graph.nodes[&0].y > NODE_HEIGHT);
    let wrapped: Vec<_> = graph.links.iter().filter(|e| e.arc).map(|e| e.id).collect();
    assert_eq!(wrapped, [4, 9, 13]);
    let lanes: BTreeSet<_> = graph
        .links
        .iter()
        .filter(|e| e.arc)
        .map(|e| e.label_y)
        .collect();
    assert_eq!(lanes.len(), 3);
    for lane in lanes {
        assert!(lane < graph.height);
        assert!(
            graph
                .nodes
                .values()
                .all(|n| (n.y - lane).abs() > NODE_HEIGHT / 2)
        );
    }
    for node in graph.nodes.values() {
        assert!(node.x >= NODE_WIDTH / 2 && node.x + NODE_WIDTH / 2 <= graph.width);
        assert!(node.y >= NODE_HEIGHT / 2 && node.y + NODE_HEIGHT / 2 <= graph.height);
    }
}

fn arrival(name: &str) -> Value {
    json!({"outcome":{"kind":"arrived"}, "snapshot":{"shot":format!("{name}.png"),"tree":format!("{name}.json")}})
}

fn step(name: &str, to: &str, arrival: &Value) -> Value {
    json!({"edge":{"from":"library/home","name":name,"to":format!("library/{to}")},"arrival":arrival,"reach":[]})
}

fn path(steps: &[Value]) -> Value {
    json!({"id":"p01","entry":"library/home","launch":arrival("home"),"steps":steps})
}

fn artifact(dir: &Path, id: &str, label: &str, png: &[u8]) {
    fs::write(dir.join(format!("{id}.png")), png).unwrap();
    fs::write(
        dir.join(format!("{id}.json")),
        json!({"root":element(id,label),"probes":[]}).to_string(),
    )
    .unwrap();
}

fn trace(f: &Flows, dir: &Path, label: &str, paths: &[Value]) {
    profile_trace(f, dir, "phone", label, paths);
}

fn profile_trace(f: &Flows, dir: &Path, profile: &str, label: &str, paths: &[Value]) {
    let digest = f.plan_digest(profile, None);
    fs::create_dir_all(dir).unwrap();
    artifact(dir, "home", "Home", b"home");
    artifact(dir, "photo", label, label.as_bytes());
    fs::write(dir.join("trace.json"),json!({"version":1,"plan_digest":digest,"paths":paths,
        "provenance":{"app_sha":"sample","runner_sha":"runner","profile":profile,"toolchain":{"xcode":"27","runtime":"ios","device":"phone"}}}).to_string()).unwrap();
}

fn fixture_contexts(isolated: bool, second_launch: &str) -> [String; 2] {
    let library = if isolated {
        FLOW.replacen("title: Library", "title: Library\nisolated: true", 1)
    } else {
        FLOW.to_owned()
    };
    let second = library
        .replace("context: library", "context: second")
        .replace("launch: []", &format!("launch: [{second_launch}]"));
    let library = library.replace("launch: []", &format!("launch: [{SEMANTIC_LAUNCH}]"));
    [library, second]
}

fn fixture_flows(isolated: bool, second_launch: &str) -> Flows {
    let [library, second] = fixture_contexts(isolated, second_launch);
    Flows::with(&[("library.yaml", &library), ("second.yaml", &second)])
}

fn fixture_paths() -> [Value; 2] {
    [
        path(&[step("Open", "photo", &arrival("photo"))]),
        json!({"id": "p02", "entry": "second/home", "launch": arrival("home"), "steps": [{
            "edge": {"from": "second/home", "name": "Open", "to": "second/photo"},
            "arrival": arrival("photo"), "reach": []
        }]}),
    ]
}

fn verify_fixture(f: &Flows, dir: &str, code: i32) -> String {
    let output = cli_output(f, &["verify", ".", "--trace", dir]);
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.code(),
        Some(code),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

#[test]
fn verify_accepts_identical_screens_in_isolated_contexts_with_distinct_launches() {
    let f = fixture_flows(true, FAILURE_LAUNCH);
    let global = fixture_flows(false, FAILURE_LAUNCH);
    assert_eq!(
        f.plan_digest("phone", None),
        global.plan_digest("phone", None)
    );
    trace(&f, &f.file("head"), "Photo", &fixture_paths());

    let output = verify_fixture(&f, "head", 0);
    assert_eq!(
        output,
        "ok p01 step 0: expected library/home, arrived, reached library/home\n\
         ok p01 step 1: expected library/photo, arrived, reached library/photo\n\
         ok p02 step 0: expected second/home, arrived, reached second/home\n\
         ok p02 step 1: expected second/photo, arrived, reached second/photo\n\
         4 arrivals passed\n"
    );
}

fn assert_fixture_ambiguity(f: &Flows) {
    trace(f, &f.file("head"), "Photo", &fixture_paths());
    let output = verify_fixture(f, "head", 1);
    assert_eq!(
        output,
        "FAIL p01 step 0: expected library/home, arrived, reached an ambiguous screen: library/home, second/home\n\
         FAIL p01 step 1: expected library/photo, arrived, reached an ambiguous screen: library/photo, second/photo\n\
         FAIL p02 step 0: expected second/home, arrived, reached an ambiguous screen: library/home, second/home\n\
         FAIL p02 step 1: expected second/photo, arrived, reached an ambiguous screen: library/photo, second/photo\n\
         4 of 4 arrivals failed\n"
    );
}

#[test]
fn verify_reports_ambiguity_when_contexts_omit_isolated() {
    assert_fixture_ambiguity(&fixture_flows(false, FAILURE_LAUNCH));
}

#[test]
fn verify_reports_ambiguity_when_isolated_contexts_share_launch_arguments() {
    assert_fixture_ambiguity(&fixture_flows(true, SEMANTIC_LAUNCH));
}

#[test]
fn verify_reports_an_unknown_screen_if_only_another_isolated_context_matches() {
    let [library, second] = fixture_contexts(true, FAILURE_LAUNCH);
    let second = second.replace("all: [photo]", "all: [secondPhoto]");
    let f = Flows::with(&[("library.yaml", &library), ("second.yaml", &second)]);
    let mut paths = fixture_paths();
    for path in &mut paths {
        path["steps"][0]["arrival"] = arrival("secondPhoto");
    }
    let dir = f.file("head");
    trace(&f, &dir, "Photo", &paths);
    artifact(&dir, "secondPhoto", "Second photo", b"second photo");

    let output = verify_fixture(&f, "head", 1);
    assert!(
        output.contains(
            "FAIL p01 step 1: expected library/photo, arrived, \
             reached an unknown screen [button:secondPhoto]\n"
        ),
        "{output}"
    );
    assert!(output.ends_with("1 of 4 arrivals failed\n"), "{output}");
}

#[test]
fn verify_scopes_isolated_via_states_to_the_inherited_launch() {
    let [library, second] = fixture_contexts(true, FAILURE_LAUNCH);
    let library = library + "  - {from: photo, to: search/start, name: Search, do: []}\n";
    let second = second.replace("all: [photo]", "all: [result]");
    let search = "
context: search
title: Search
isolated: true
entries: {start: {via: library/photo}}
states:
  start: {title: Start, identify: {all: [searchStart]}}
transitions:
  - {from: start, to: details/result, name: Open result, do: []}
";
    let details = "
context: details
title: Result details
isolated: true
entries: {result: {via: search/start}}
states:
  result: {title: Result, identify: {all: [result]}}
";
    let f = Flows::with(&[
        ("library.yaml", &library),
        ("search.yaml", search),
        ("details.yaml", details),
        ("second.yaml", &second),
    ]);
    let [mut library, mut second] = fixture_paths();
    library["steps"].as_array_mut().unwrap().extend([
        json!({
            "edge": {"from": "library/photo", "name": "Search", "to": "search/start"},
            "arrival": arrival("searchStart"), "reach": []
        }),
        json!({
            "edge": {"from": "search/start", "name": "Open result", "to": "details/result"},
            "arrival": arrival("result"), "reach": []
        }),
    ]);
    second["steps"][0]["arrival"] = arrival("result");
    let dir = f.file("head");
    trace(&f, &dir, "Photo", &[library, second]);
    artifact(&dir, "searchStart", "Search", b"search");
    artifact(&dir, "result", "Result", b"result");

    let output = verify_fixture(&f, "head", 0);
    for arrival in [
        "ok p01 step 2: expected search/start, arrived, reached search/start",
        "ok p01 step 3: expected details/result, arrived, reached details/result",
        "ok p02 step 1: expected second/photo, arrived, reached second/photo",
    ] {
        assert!(output.contains(arrival), "{output}");
    }
    assert!(output.ends_with("6 arrivals passed\n"), "{output}");
}

fn shared_error_fixture() -> (Flows, [Value; 2]) {
    let [library, second] = fixture_contexts(true, FAILURE_LAUNCH);
    let second = second.replace("all: [photo]", "all: [secondPhoto]")
        + "  - {from: photo, to: shared/loadError, name: Fail, do: []}\n";
    let shared = "
context: shared
title: Shared
entries: {loadError: {via: second/photo}}
states:
  loadError: {title: Load error, identify: {all: [loadError]}}
";
    let f = Flows::with(&[
        ("library.yaml", &library),
        ("second.yaml", &second),
        ("shared.yaml", shared),
    ]);
    let mut paths = fixture_paths();
    paths[1]["steps"][0]["arrival"] = arrival("secondPhoto");
    paths[1]["steps"].as_array_mut().unwrap().push(json!({
        "edge": {"from": "second/photo", "name": "Fail", "to": "shared/loadError"},
        "arrival": arrival("loadError"), "reach": []
    }));
    (f, paths)
}

fn shared_error_trace(f: &Flows, side: &str, paths: &[Value]) {
    let dir = f.file(side);
    trace(f, &dir, "Photo", paths);
    artifact(&dir, "secondPhoto", "Second photo", b"second photo");
    artifact(&dir, "loadError", "Load error", b"load error");
}

#[test]
fn verify_and_review_reject_an_arrival_also_matching_a_shared_error() {
    let (f, paths) = shared_error_fixture();
    for side in ["base", "head"] {
        shared_error_trace(&f, side, &paths);
    }
    let mut root = element("photo", "Photo");
    root["children"] = json!([element("loadError", "Load error")]);
    fs::write(
        f.file("head/photo.json"),
        json!({"root": root, "probes": []}).to_string(),
    )
    .unwrap();

    let output = verify_fixture(&f, "head", 1);
    assert!(
        output.contains(
            "FAIL p01 step 1: expected library/photo, arrived, \
             reached an ambiguous screen: library/photo, shared/loadError\n"
        ),
        "{output}"
    );
    assert!(output.ends_with("1 of 5 arrivals failed\n"), "{output}");

    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    assert_eq!(data["base"]["checks"][1]["passed"], true);
    let check = &data["head"]["checks"][1];
    assert_eq!(
        check["classification"],
        json!({"kind": "ambiguous", "states": ["library/photo", "shared/loadError"]})
    );
    assert_eq!(check["passed"], false);
    assert_eq!(
        data["edges"][0]["difference"]["status"],
        "unreached_in_head"
    );
}

#[test]
fn verify_names_a_shared_error_in_a_timed_out_snapshot() {
    let (f, mut paths) = shared_error_fixture();
    let mut timeout = arrival("loadError");
    timeout["outcome"]["kind"] = "timed_out".into();
    paths[0]["steps"][0]["arrival"] = timeout;
    shared_error_trace(&f, "head", &paths);

    let output = verify_fixture(&f, "head", 1);
    assert!(
        output.contains(
            "FAIL p01 step 1: expected library/photo, timed_out, reached shared/loadError\n"
        ),
        "{output}"
    );
    assert!(output.ends_with("1 of 5 arrivals failed\n"), "{output}");
}

fn lock_overlay_fixture() -> (Flows, Value) {
    let shared = "
context: shared
title: Shared
entries: {home: {launch: []}}
states:
  home: {title: Home, identify: {all: [home]}}
  viewer: {title: Viewer, identify: {all: [viewer]}}
transitions:
  - {from: home, to: fixture/photo, name: Open, do: []}
";
    let fixture = "
context: fixture
title: Fixture
isolated: true
entries: {photo: {via: shared/home}}
states:
  photo: {title: Photo, identify: {all: [photo]}}
transitions:
  - {from: photo, to: shared/viewer, name: View, do: [{tap: openViewer}]}
";
    let pin = "
context: pin
title: PIN
isolated: true
entries: {lock: {launch: [--pin]}}
states:
  lock: {title: Lock, identify: {all: [lock]}}
  error: {title: Lock error, identify: {all: [lockError]}}
  macError: {title: Mac lock error, only: {platform: macos}, identify: {all: [lockError]}}
";
    let f = Flows::with(&[
        ("shared.yaml", shared),
        ("fixture.yaml", fixture),
        ("pin.yaml", pin),
    ]);
    let path = json!({"id": "p01", "entry": "shared/home", "launch": arrival("home"), "steps": [
        {"edge": {"from": "shared/home", "name": "Open", "to": "fixture/photo"},
         "arrival": arrival("photo"), "reach": []},
        {"edge": {"from": "fixture/photo", "name": "View", "to": "shared/viewer"},
         "arrival": arrival("viewer"), "reach": []}
    ]});
    (f, path)
}

fn lock_overlay_trace(f: &Flows, side: &str, path: &Value, overlays: &[&str]) {
    let dir = f.file(side);
    trace(f, &dir, "Photo", std::slice::from_ref(path));
    artifact(&dir, "viewer", "Viewer", b"viewer");
    for id in overlays {
        let file = dir.join(format!("{id}.json"));
        let mut snapshot: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        snapshot["root"]["children"] = json!([element("lockError", "Lock error")]);
        fs::write(file, snapshot.to_string()).unwrap();
    }
}

#[test]
fn verify_and_review_choose_scope_for_each_expected_state() {
    let (f, path) = lock_overlay_fixture();
    lock_overlay_trace(&f, "base", &path, &[]);
    lock_overlay_trace(&f, "head", &path, &["home", "photo", "viewer"]);

    assert_eq!(
        verify_fixture(&f, "head", 1),
        "FAIL p01 step 0: expected shared/home, arrived, reached an ambiguous screen: pin/error, shared/home\n\
         ok p01 step 1: expected fixture/photo, arrived, reached fixture/photo\n\
         FAIL p01 step 2: expected shared/viewer, arrived, reached an ambiguous screen: pin/error, shared/viewer\n\
         2 of 3 arrivals failed\n"
    );

    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    let checks = data["head"]["checks"].as_array().unwrap();
    assert_eq!(checks.len(), 3);
    for ((check, classification), passed) in checks
        .iter()
        .zip([
            json!({"kind": "ambiguous", "states": ["pin/error", "shared/home"]}),
            json!({"kind": "known", "state": "fixture/photo"}),
            json!({"kind": "ambiguous", "states": ["pin/error", "shared/viewer"]}),
        ])
        .zip([false, true, false])
    {
        assert_eq!(check["classification"], classification);
        assert_eq!(check["passed"], passed);
    }
    let view = data["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["key"]["to"] == "shared/viewer")
        .unwrap();
    assert_eq!(view["difference"]["status"], "unreached_in_head");
}

#[test]
fn verify_uses_the_expected_scope_for_timed_out_and_failed_snapshots() {
    let (f, mut path) = lock_overlay_fixture();
    let [timeout, failed] = [
        json!({"kind": "timed_out"}),
        json!({"kind": "action_failed", "action": 0, "message": "missing control"}),
    ]
    .map(|outcome| {
        path["steps"][1]["arrival"]["outcome"] = outcome;
        lock_overlay_trace(&f, "head", &path, &["viewer"]);
        verify_fixture(&f, "head", 1)
    });
    assert_eq!(
        [
            timeout.lines().nth(2).unwrap(),
            failed.lines().nth(2).unwrap()
        ],
        [
            "FAIL p01 step 2: expected shared/viewer, timed_out, reached an ambiguous screen: pin/error, shared/viewer",
            "FAIL p01 step 2: expected shared/viewer, action_failed [0]: missing control, reached an ambiguous screen: pin/error, shared/viewer",
        ]
    );
}

#[test]
fn review_shows_isolated_fixture_classifications_on_both_sides() {
    let f = fixture_flows(true, FAILURE_LAUNCH);
    let paths = fixture_paths();
    for side in ["base", "head"] {
        trace(&f, &f.file(side), "Photo", &paths);
    }

    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    for side in ["base", "head"] {
        let states = [
            "library/home",
            "library/photo",
            "second/home",
            "second/photo",
        ];
        let checks = data[side]["checks"].as_array().unwrap();
        assert_eq!(checks.len(), states.len());
        for (check, state) in checks.iter().zip(states) {
            assert_eq!(
                check["classification"],
                json!({"kind": "known", "state": state})
            );
            assert_eq!(check["passed"], true);
        }
    }
    for item in ["states", "edges"] {
        for entry in data[item].as_array().unwrap() {
            assert_eq!(entry["difference"]["status"], "same", "{entry}");
            assert_eq!(entry["difference"]["compared"], 1, "{entry}");
        }
    }
}

fn state(review: &Review, id: &str) -> Status {
    review
        .states
        .iter()
        .find(|s| s.id.state.as_str() == id)
        .unwrap()
        .difference
        .status
}

fn two_opens() -> Flows {
    let repeated = format!(
        "{}  detail: {{title: Detail, identify: {{all: [detail]}}}}\n  archive: {{title: Archive, identify: {{all: [archive]}}}}\ntransitions:\n  - {{from: home, to: photo, name: Open, do: []}}\n  - {{from: photo, to: detail, name: Detail, do: []}}\n  - {{from: photo, to: archive, name: Archive, do: []}}\n",
        FLOW.split_once("transitions:").unwrap().0,
    );
    Flows::with(&[("library.yaml", &repeated)])
}

fn not_run() -> Value {
    json!({"outcome":{"kind":"not_run"}})
}

fn two_open_paths(first: &Value, second: &Value) -> [Value; 2] {
    let follow = |name: &str, to: &str| {
        let mut follow = step(name, to, &not_run());
        follow["edge"]["from"] = "library/photo".into();
        follow
    };
    let mut later = path(&[step("Open", "photo", second), follow("Archive", "archive")]);
    later["id"] = "p02".into();
    [
        path(&[step("Open", "photo", first), follow("Detail", "detail")]),
        later,
    ]
}

#[test]
fn review_pairs_all_arrivals_by_their_planned_position() {
    let f = two_opens();
    let (base, head) = (f.file("base"), f.file("head"));
    let not_run = not_run();
    let paths = two_open_paths;
    let photo = arrival("photo");
    trace(&f, &base, "Same", &paths(&not_run, &photo));
    trace(&f, &head, "Same", &paths(&photo, &photo));

    let args = [
        "review", ".", "--base", "base", "--head", "head", "--out", "out",
    ];
    let inspect =
        |status: &str, position: usize, compared: usize, changed: usize, one_sided: usize| {
            cli(&f, &args);
            let data = page_data(&f);
            for (group, field, key) in
                [("states", "id", "library/photo"), ("edges", "name", "Open")]
            {
                let item = data[group]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| {
                        let fields = if group == "edges" { &item["key"] } else { item };
                        fields[field] == key
                    })
                    .unwrap();
                let d = &item["difference"];
                assert_eq!(d["status"], status, "{group}: {d}");
                assert_eq!(d["base"], position, "{group}: {d}");
                assert_eq!(d["head"], position, "{group}: {d}");
                assert_eq!(d["compared"], compared, "{group}: {d}");
                assert_eq!(d["changed"], changed, "{group}: {d}");
                assert_eq!(d["one_sided"], one_sided, "{group}: {d}");
            }
            data
        };
    let data = inspect("changed", 1, 1, 0, 1);
    assert_eq!(data["base"]["checks"].as_array().unwrap().len(), 6);
    assert_eq!(data["base"]["checks"][1]["outcome"], "not_run");
    assert_eq!(data["base"]["checks"][4]["path"], "p02");

    trace(&f, &base, "Same", &paths(&photo, &photo));
    let unexpected = arrival("home");
    let mut first = photo.clone();
    first["snapshot"]["settled"] = false.into();
    trace(&f, &head, "Same", &paths(&photo, &first));
    inspect("inconclusive", 1, 2, 0, 0);
    trace(&f, &head, "Same", &paths(&first, &unexpected));
    let data = inspect("changed", 4, 1, 0, 1);
    assert_eq!(data["head"]["checks"][4]["expected"], "library/photo");
    assert_eq!(
        data["head"]["checks"][4]["classification"]["state"],
        "library/home"
    );
    assert_eq!(data["head"]["checks"][4]["passed"], false);
    let home = data["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|state| state["id"] == "library/home")
        .unwrap();
    assert_eq!(home["difference"]["status"], "same");
    assert_eq!(home["difference"]["compared"], 2);

    trace(&f, &base, "Same", &paths(&photo, &not_run));
    trace(&f, &head, "Same", &paths(&not_run, &photo));
    inspect("changed", 1, 0, 0, 2);

    trace(&f, &base, "Same", &paths(&not_run, &not_run));
    inspect("unreached_in_base", 4, 0, 0, 1);
    trace(&f, &head, "Same", &paths(&not_run, &not_run));
    inspect("unreached_in_both", 1, 0, 0, 0);
    trace(&f, &base, "Same", &paths(&not_run, &photo));
    inspect("unreached_in_head", 4, 0, 0, 1);

    let home = arrival("home");
    trace(&f, &base, "Same", &paths(&home, &home));
    trace(&f, &head, "Same", &paths(&home, &home));
    inspect("unreached_in_both", 1, 0, 0, 0);
}

fn cli_output(f: &Flows, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flowreview"))
        .current_dir(f.dir())
        .args(args)
        .output()
        .unwrap()
}

fn cli(f: &Flows, args: &[&str]) {
    let run = cli_output(f, args);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

fn page_payload(f: &Flows) -> Value {
    let html = fs::read_to_string(f.file("out/index.html")).unwrap();
    let data = html
        .split_once("<script type=\"application/json\" id=\"data\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    serde_json::from_str(data).unwrap()
}

fn page_data(f: &Flows) -> Value {
    let mut data = page_payload(f);
    assert_eq!(data["profiles"].as_array().unwrap().len(), 1);
    data["profiles"][0].take()
}

const REVIEW_ARGS: &[&str] = &[
    "review", ".", "--base", "base", "--head", "head", "--out", "out",
];

#[test]
fn review_marks_a_wait_check_failure_as_a_failing_arrival() {
    let flow = FLOW.replace("do: []", "do: [{wait: preview, forbid: [staleRaster]}]");
    let f = Flows::with(&[("library.yaml", &flow)]);
    let mut open = step("Open", "photo", &arrival("photo"));
    open["wait_trees"] = json!({"0": "trees/p01-1-wait0.json"});
    let paths = [path(&[open])];
    for (side, children) in [
        ("base", json!([])),
        ("head", json!([element("staleRaster", "Stale")])),
    ] {
        trace(&f, &f.file(side), "Same", &paths);
        let mut preview = element("preview", "Preview");
        preview["children"] = children;
        fs::create_dir_all(f.file(&format!("{side}/trees"))).unwrap();
        fs::write(
            f.file(&format!("{side}/trees/p01-1-wait0.json")),
            json!({"root": preview, "probes": []}).to_string(),
        )
        .unwrap();
    }
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    assert_eq!(data["base"]["checks"][1]["passed"], true);
    assert_eq!(data["head"]["checks"][1]["passed"], false);
    assert_eq!(data["states"][1]["difference"]["status"], "same");
    assert_eq!(
        data["head"]["checks"][1]["wait_failures"],
        json!([{
            "action": 0, "problem": "forbidden element", "matcher": {"id": "staleRaster"},
            "tree": "trees/p01-1-wait0.json"
        }])
    );
}

#[test]
fn review_marks_an_arrival_with_a_forbidden_element_as_failing() {
    let flow = FLOW.replace(
        "identify: {all: [photo]}",
        "identify: {all: [photo]}, forbid: [privateName]",
    );
    let f = Flows::with(&[("library.yaml", &flow)]);
    let mut photo = arrival("photo");
    trace(
        &f,
        &f.file("base"),
        "Same",
        &[path(&[step("Open", "photo", &photo)])],
    );
    photo["forbidden_tree"] = "photo-forbidden.json".into();
    trace(
        &f,
        &f.file("head"),
        "Same",
        &[path(&[step("Open", "photo", &photo)])],
    );
    fs::write(
        f.file("head/photo-forbidden.json"),
        json!({"root":element("privateName", "Private"),"probes":[]}).to_string(),
    )
    .unwrap();
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    assert_eq!(data["base"]["checks"][1]["passed"], true);
    assert_eq!(data["head"]["checks"][1]["passed"], false);
    assert_eq!(data["states"][1]["difference"]["status"], "same");
    assert_eq!(
        data["head"]["checks"][1]["forbidden_elements"],
        json!([{"matcher": {"id": "privateName"}, "tree": "photo-forbidden.json"}])
    );
}

fn profile_traces() -> Flows {
    let profiles = super::support::PROFILES.replace(
        "language: ja, region: JP, text_size: L",
        "language: en, region: US, text_size: L, appearance: dark, tolerance: 2",
    );
    let f = Flows::with(&[("library.yaml", FLOW), ("profiles.yaml", &profiles)]);
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    for (dir, profile, value) in [
        ("base", "phone", 100),
        ("head", "phone", 102),
        ("old", "mac", 100),
        ("new", "mac", 101),
    ] {
        let dir = f.file(dir);
        profile_trace(&f, &dir, profile, "Photo", &paths);
        fs::write(dir.join("photo.png"), rgb((1, 1), &[value, 0, 0])).unwrap();
    }
    f
}

#[test]
fn review_pairs_by_profile_in_either_order_and_lists_all_profiles() {
    let f = profile_traces();
    for [base_first, base_second, head_first, head_second] in [
        ["base", "old", "new", "head"],
        ["old", "base", "head", "new"],
    ] {
        cli(
            &f,
            &[
                "review",
                ".",
                "--base",
                base_first,
                "--base",
                base_second,
                "--head",
                head_first,
                "--head",
                head_second,
                "--out",
                "out",
            ],
        );
        let data = page_payload(&f);
        let profiles = data["profiles"].as_array().unwrap();
        assert_eq!(profiles.len(), 2);
        for (profile, (id, language, region, size, appearance, status)) in profiles.iter().zip([
            ("mac", "en", "US", "L", "dark", "same"),
            ("phone", "ja", "JP", "AX3", "light", "changed"),
        ]) {
            assert_eq!(profile["id"], id);
            assert_eq!(profile["language"], language);
            assert_eq!(profile["region"], region);
            assert_eq!(profile["text_size"], size);
            assert_eq!(profile["appearance"], appearance);
            assert_eq!(profile["base"]["profile"], id);
            assert_eq!(profile["head"]["profile"], id);
            assert_eq!(profile["map"]["nodes"], json!({}));
            assert_eq!(profile["contexts"][0]["id"], "library");
            assert_eq!(profile["states"][1]["difference"]["status"], status);
            assert_eq!(profile["edges"][0]["difference"]["status"], status);
            assert_eq!(profile["captions"], json!({}));
        }
        assert!(profiles[0]["head"]["tolerance_note"].is_string());
        assert!(profiles[1]["head"]["tolerance_note"].is_null());
        assert_eq!(profiles[0]["base"]["shots"], profiles[1]["base"]["shots"]);
        assert_ne!(profiles[0]["head"]["shots"], profiles[1]["head"]["shots"]);
        assert_eq!(fs::read_dir(f.file("out/shots")).unwrap().count(), 4);
    }
}

#[test]
fn review_refuses_an_unpaired_profile_on_either_side() {
    let f = profile_traces();
    for (extra, dir, missing) in [("--base", "old", "head"), ("--head", "new", "base")] {
        let mut args = REVIEW_ARGS.to_vec();
        args.extend([extra, dir]);
        let run = cli_output(&f, &args);
        assert_eq!(run.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains(&format!("profile mac has no {missing} trace")),
            "{stderr}"
        );
        assert!(!f.file("out").exists());
    }
}

#[test]
fn review_refuses_a_duplicate_profile_on_either_side() {
    let f = profile_traces();
    for (side, original) in [("base", "base"), ("head", "head")] {
        let duplicate = format!("{side}-copy");
        fs::create_dir_all(f.file(&duplicate)).unwrap();
        for artifact in fs::read_dir(f.file(original)).unwrap() {
            let artifact = artifact.unwrap();
            fs::copy(
                artifact.path(),
                f.file(&duplicate).join(artifact.file_name()),
            )
            .unwrap();
        }
        let flag = format!("--{side}");
        let mut args = REVIEW_ARGS.to_vec();
        args.extend([flag.as_str(), duplicate.as_str()]);
        let run = cli_output(&f, &args);
        assert_eq!(run.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains(&format!("duplicate {side} trace for profile phone")),
            "{stderr}"
        );
        assert!(!f.file("out").exists());
    }
}

fn set_provenance(f: &Flows, dir: &str, field: &str, value: &str) {
    let path = f.file(dir).join("trace.json");
    let mut trace: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    trace["provenance"][field] = value.into();
    fs::write(&path, trace.to_string()).unwrap();
}

#[test]
fn review_accepts_a_shared_dirty_revision_only_with_its_content() {
    for (app_sha, accepted) in [("abc-dirty-0123", true), ("abc-dirty", false), ("", false)] {
        let f = profile_traces();
        for dir in ["base", "old"] {
            set_provenance(&f, dir, "app_sha", app_sha);
        }
        let run = cli_output(
            &f,
            &[
                "review", ".", "--base", "base", "--base", "old", "--head", "head", "--head",
                "new", "--out", "out",
            ],
        );
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.success(), accepted, "{app_sha}: {stderr}");
        if !accepted {
            assert!(
                stderr.contains(&format!(
                    "record the app revision {app_sha:?}, which names no content"
                )),
                "{stderr}"
            );
            assert!(!f.file("out").exists());
        }
    }
}

#[test]
fn review_refuses_one_side_from_two_app_revisions() {
    for (side, dir) in [("base", "old"), ("head", "new")] {
        let f = profile_traces();
        set_provenance(&f, dir, "app_sha", "other");
        let run = cli_output(
            &f,
            &[
                "review", ".", "--base", "base", "--base", "old", "--head", "head", "--head",
                "new", "--out", "out",
            ],
        );
        assert_eq!(run.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            stderr.contains(&format!("{side} traces come from different app revisions")),
            "{stderr}"
        );
        assert!(!f.file("out").exists());
    }
}

#[test]
fn review_compares_a_pair_only_from_one_runner_build_with_its_content() {
    for (base, head, refusal) in [
        (
            "runner",
            "other",
            Some("traces of profile phone come from different runner builds: runner and other"),
        ),
        (
            "runner-dirty",
            "runner-dirty",
            Some("record the runner revision \"runner-dirty\", which names no content"),
        ),
        (
            "",
            "",
            Some("record the runner revision \"\", which names no content"),
        ),
        ("runner-dirty-0123", "runner-dirty-0123", None),
    ] {
        let f = profile_traces();
        set_provenance(&f, "base", "runner_sha", base);
        set_provenance(&f, "head", "runner_sha", head);
        let run = cli_output(&f, REVIEW_ARGS);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert_eq!(run.status.success(), refusal.is_none(), "{head}: {stderr}");
        if let Some(refusal) = refusal {
            assert!(stderr.contains(refusal), "{stderr}");
            assert!(!f.file("out").exists());
        }
    }
}

#[cfg(unix)]
#[test]
fn caption_includes_changes_in_the_second_profile_and_skips_an_unchanged_profile() {
    let f = profile_traces();
    fs::write(
        f.file("agent.sh"),
        include_str!("../fixtures/caption-agent.sh"),
    )
    .unwrap();
    let traces = [
        "--base", "old", "--head", "new", "--base", "base", "--head", "head",
    ];
    let mut caption = vec!["caption", ".", "--agent", "sh agent.sh", "--cache", "cache"];
    caption.extend(traces);
    cli(&f, &caption);
    assert_eq!(fs::read_to_string(f.file("calls")).unwrap(), "called\n");
    let mut review = vec!["review", ".", "--out", "out", "--captions", "cache"];
    review.extend(traces);
    cli(&f, &review);
    let data = page_payload(&f);
    assert_eq!(data["profiles"][0]["captions"], json!({}));
    assert_eq!(
        data["profiles"][1]["captions"]["1"]["caption"]["summary"],
        "CLI result"
    );
}

fn set_tolerance(f: &Flows, value: u8) {
    fs::write(
        f.file("profiles.yaml"),
        profiles_with_tolerance(&value.to_string()),
    )
    .unwrap();
}

fn photo_traces() -> Flows {
    let f = flows();
    let arrivals = [path(&[step("Open", "photo", &arrival("photo"))])];
    for side in ["base", "head"] {
        trace(&f, &f.file(side), "Same", &arrivals);
    }
    f
}

fn png(
    (width, height): (usize, usize),
    color: ColorSpace,
    depth: BitDepth,
    samples: &[u8],
    exif: Option<&[u8]>,
) -> Vec<u8> {
    let options = EncoderOptions::new(width, height, color, depth);
    let mut encoder = PngEncoder::new(samples, options);
    if let Some(exif) = exif {
        encoder.add_exif_segment(exif);
    }
    let mut bytes = Vec::new();
    encoder.encode(&mut bytes).unwrap();
    bytes
}

fn rgb(dimensions: (usize, usize), samples: &[u8]) -> Vec<u8> {
    png(dimensions, ColorSpace::RGB, BitDepth::Eight, samples, None)
}

fn screenshot_pair(f: &Flows, base: &[u8], head: &[u8]) {
    assert_ne!(base, head);
    fs::write(f.file("base/photo.png"), base).unwrap();
    fs::write(f.file("head/photo.png"), head).unwrap();
}

fn assert_photo_status(f: &Flows, status: &str) {
    cli(f, REVIEW_ARGS);
    let data = page_data(f);
    for difference in [
        &data["states"][1]["difference"],
        &data["edges"][0]["difference"],
    ] {
        assert_eq!(difference["status"], status, "{difference}");
        assert_eq!(difference["changes"], json!([]));
    }
    assert_eq!(data["states"][0]["difference"]["status"], "same");
}

#[test]
fn screenshot_samples_within_tolerance_are_same() {
    let f = photo_traces();
    screenshot_pair(
        &f,
        &rgb((2, 1), &[0, 255, 8, 40, 60, 80]),
        &rgb((2, 1), &[2, 253, 8, 41, 60, 80]),
    );
    set_tolerance(&f, 2);
    assert_photo_status(&f, "same");
}

#[test]
fn one_screenshot_sample_over_tolerance_is_changed() {
    let f = photo_traces();
    screenshot_pair(
        &f,
        &rgb((2, 1), &[0, 255, 8, 40, 60, 80]),
        &rgb((2, 1), &[2, 253, 8, 40, 60, 83]),
    );
    set_tolerance(&f, 2);
    assert_photo_status(&f, "changed");
}

#[test]
fn screenshots_with_different_dimensions_are_changed() {
    let f = photo_traces();
    let samples = [0, 255, 8, 40, 60, 80];
    screenshot_pair(&f, &rgb((2, 1), &samples), &rgb((1, 2), &samples));
    set_tolerance(&f, 2);
    assert_photo_status(&f, "changed");
}

#[test]
fn a_header_after_the_end_does_not_hide_different_dimensions() {
    let f = photo_traces();
    let samples = [255, 0, 0, 0, 0, 255];
    let tall = rgb((1, 2), &samples);
    let wide_with_tall_header = [&rgb((2, 1), &samples)[..], &tall[8..33]].concat();
    screenshot_pair(&f, &tall, &wide_with_tall_header);
    set_tolerance(&f, 2);
    assert_photo_status(&f, "changed");
}

#[test]
fn screenshots_with_different_png_color_types_are_changed() {
    let f = photo_traces();
    set_tolerance(&f, 255);
    screenshot_pair(
        &f,
        &rgb_with_black_transparent(&[12, 34, 56]),
        &png(
            (1, 1),
            ColorSpace::RGBA,
            BitDepth::Eight,
            &[12, 34, 56, 255],
            None,
        ),
    );
    assert_photo_status(&f, "changed");
}

const TRNS_BLACK: &[u8] = b"\0\0\0\x06tRNS\0\0\0\0\0\0\x6e\xa6\x07\x91";

fn rgb_with_black_transparent(samples: &[u8]) -> Vec<u8> {
    let mut png = rgb((1, 1), samples);
    png.splice(33..33, TRNS_BLACK.iter().copied());
    png
}

#[test]
fn transparency_declared_on_one_side_compares_alpha() {
    let opaque = photo_traces();
    set_tolerance(&opaque, 2);
    screenshot_pair(
        &opaque,
        &rgb((1, 1), &[12, 34, 56]),
        &rgb_with_black_transparent(&[12, 34, 56]),
    );
    assert_photo_status(&opaque, "same");

    let transparent = photo_traces();
    set_tolerance(&transparent, 2);
    screenshot_pair(
        &transparent,
        &rgb((1, 1), &[0, 0, 0]),
        &rgb_with_black_transparent(&[0, 0, 0]),
    );
    assert_photo_status(&transparent, "changed");
}

#[test]
fn screenshots_with_sixteen_bit_depth_are_changed() {
    let f = photo_traces();
    set_tolerance(&f, 255);
    let sixteen = |exif| png((1, 1), ColorSpace::Luma, BitDepth::Sixteen, &[0, 0], exif);
    screenshot_pair(&f, &sixteen(None), &sixteen(Some(b"II\x2a\0")));
    assert_photo_status(&f, "changed");
}

#[test]
fn zero_screenshot_tolerance_compares_png_bytes_not_samples() {
    let f = photo_traces();
    let pixels = [0, 255, 8];
    screenshot_pair(
        &f,
        &rgb((1, 1), &pixels),
        &png(
            (1, 1),
            ColorSpace::RGB,
            BitDepth::Eight,
            &pixels,
            Some(b"II\x2a\0"),
        ),
    );
    assert_photo_status(&f, "changed");
    set_tolerance(&f, 0);
    assert_photo_status(&f, "changed");
    set_tolerance(&f, 1);
    assert_photo_status(&f, "same");
}

#[test]
fn screenshot_decode_error_names_the_file() {
    let f = photo_traces();
    let valid = rgb((1, 1), &[0, 255, 8]);
    let no_idat = [&valid[..33], &valid[valid.len() - 12..]].concat();
    let idat = valid.windows(4).position(|w| w == b"IDAT").unwrap();
    let idat_len = u32::from_be_bytes(valid[idat - 4..idat].try_into().unwrap()) as usize;
    let mut bad_idat_crc = valid.clone();
    bad_idat_crc[idat + 4 + idat_len] ^= 0xff;
    set_tolerance(&f, 2);
    let truncated = &valid[..valid.len() - 1];
    let two_headers = [&valid[..33], &valid[8..]].concat();
    let mut bad_exif = png(
        (1, 1),
        ColorSpace::RGB,
        BitDepth::Eight,
        &[0, 255, 8],
        Some(b"II\x2a\0"),
    );
    let exif = bad_exif.windows(4).position(|w| w == b"eXIf").unwrap();
    bad_exif[exif + 4] ^= 0xff;
    for invalid in [
        b"not a PNG".as_slice(),
        &no_idat,
        &bad_idat_crc,
        truncated,
        &two_headers,
        &bad_exif,
    ] {
        screenshot_pair(&f, &valid, invalid);
        let output = cli_output(&f, REVIEW_ARGS);
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("head/photo.png"), "{stderr}");
        assert!(!f.file("out/index.html").exists());
    }
}

#[test]
fn review_page_notes_only_nonzero_screenshot_tolerance() {
    let f = photo_traces();
    set_tolerance(&f, 0);
    cli(&f, REVIEW_ARGS);
    assert!(page_data(&f)["head"]["tolerance_note"].is_null());
    set_tolerance(&f, 2);
    cli(&f, REVIEW_ARGS);
    assert_eq!(
        page_data(&f)["head"]["tolerance_note"],
        "Screenshot comparison allows a difference of up to 2 per pixel channel."
    );
}

#[test]
fn cli_reviews_changed_and_identical_traces_and_escapes_hostile_labels() {
    let f = flows();
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    let hostile = "</script><img src=x onerror='alert(1)'>&";
    trace(&f, &f.file("base"), "Original", &paths);
    trace(&f, &f.file("head"), hostile, &paths);
    cli(
        &f,
        &[
            "review", ".", "--base", "base", "--head", "head", "--out", "out",
        ],
    );
    let data = page_data(&f);
    assert_eq!(data["states"][1]["difference"]["status"], "changed");
    assert_eq!(data["edges"][0]["difference"]["status"], "changed");
    let edit = &data["states"][1]["difference"]["changes"][0];
    assert_eq!(edit["field"], "label");
    assert_eq!(edit["before"], "Original");
    assert_eq!(edit["after"], hostile);
    assert!(
        !fs::read_to_string(f.file("out/index.html"))
            .unwrap()
            .contains(hostile)
    );
    for side in ["base", "head"] {
        for shot in data[side]["shots"].as_object().unwrap().values() {
            assert!(f.file("out").join(shot.as_str().unwrap()).is_file());
        }
    }
    cli(
        &f,
        &[
            "review", ".", "--base", "base", "--head", "base", "--out", "out",
        ],
    );
    let data = page_data(&f);
    assert_eq!(data["contexts"][0]["differences"], 0);
    for group in ["states", "edges"] {
        assert!(
            data[group]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["difference"]["status"] == "same")
        );
    }
}

#[test]
fn review_reports_accessibility_changes_even_when_pixels_match() {
    let f = flows();
    let (base, head) = (f.file("base"), f.file("head"));
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    trace(&f, &base, "Same", &paths);
    trace(&f, &head, "Same", &paths);
    let args = [
        "review", ".", "--base", "base", "--head", "head", "--out", "out",
    ];
    artifact(&head, "photo", "New label", b"Same");
    cli(&f, &args);
    let data = page_data(&f);
    for diff in [
        &data["states"][1]["difference"],
        &data["edges"][0]["difference"],
    ] {
        assert_eq!(diff["status"], "changed");
        assert_eq!(diff["changes"][0]["field"], "label");
    }
    artifact(&head, "photo", "Same", b"new pixels");
    cli(&f, &args);
    let data = page_data(&f);
    assert_eq!(data["states"][1]["difference"]["status"], "changed");
    assert_eq!(data["states"][1]["difference"]["changes"], json!([]));
}

#[test]
fn review_reports_unsettled_frames_without_failing_arrival_checks() {
    let f = flows();
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    trace(&f, &f.file("base"), "Same", &paths);
    let mut head = paths;
    head[0]["steps"][0]["arrival"]["snapshot"]["settled"] = false.into();
    trace(&f, &f.file("head"), "Same", &head);
    set_tolerance(&f, 2);
    let args = [
        "review", ".", "--base", "base", "--head", "head", "--out", "out",
    ];
    for pixels in [b"Same".as_slice(), b"new pixels".as_slice()] {
        artifact(&f.file("head"), "photo", "Same", pixels);
        cli(&f, &args);
        let data = page_data(&f);
        assert_eq!(data["states"][1]["difference"]["status"], "inconclusive");
        assert_eq!(data["edges"][0]["difference"]["status"], "inconclusive");
        assert_eq!(data["contexts"][0]["differences"], 2);
        assert_eq!(data["contexts"][0]["inconclusive"], 2);
        assert_eq!(data["base"]["checks"][1]["screenshot_settled"], true);
        assert_eq!(data["head"]["checks"][1]["screenshot_settled"], false);
        assert_eq!(data["head"]["checks"][1]["passed"], true);
    }
    artifact(&f.file("head"), "photo", "New label", b"new pixels");
    cli(&f, &args);
    let data = page_data(&f);
    assert_eq!(data["states"][1]["difference"]["status"], "changed");
    assert_eq!(data["edges"][0]["difference"]["status"], "changed");
    assert_eq!(data["contexts"][0]["inconclusive"], 0);
}

#[test]
fn review_rejects_two_traces_from_other_flows_or_with_changed_paths() {
    let f = flows();
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    trace(&f, &f.file("base"), "Old", &paths);
    trace(&f, &f.file("head"), "New", &paths);
    let stale = f.file("library.yaml");
    fs::write(&stale, FLOW.replace("do: []", "do: [{tap: next}]")).unwrap();
    let rejects = || {
        let run = Command::new(env!("CARGO_BIN_EXE_flowreview"))
            .current_dir(f.dir())
            .args([
                "review", ".", "--base", "base", "--head", "head", "--out", "out",
            ])
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&run.stderr)
                .contains("captured from other flows and must be captured again"),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(!f.file("out/index.html").exists());
    };
    rejects();
    fs::write(stale, FLOW).unwrap();
    let mut edited = paths;
    edited[0]["id"] = "p02".into();
    trace(&f, &f.file("head"), "New", &edited);
    rejects();
}

#[cfg(unix)]
#[test]
fn caption_caches_each_meta_and_review_reads_its_cache() {
    let f = flows();
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    trace(&f, &f.file("base"), "Original", &paths);
    trace(&f, &f.file("head"), "Updated", &paths);
    fs::write(
        f.file("agent.sh"),
        include_str!("../fixtures/caption-agent.sh"),
    )
    .unwrap();
    let args = |meta| {
        [
            "caption",
            ".",
            "--base",
            "base",
            "--head",
            "head",
            "--agent",
            "sh agent.sh",
            "--agent-meta",
            meta,
            "--cache",
            "cache",
        ]
    };
    cli(&f, &args("{}"));
    let second = args(r#"{"model":"second"}"#);
    cli(&f, &second);
    assert_eq!(
        fs::read_to_string(f.file("calls")).unwrap(),
        "called\ncalled\n"
    );
    fs::remove_file(f.file("agent.sh")).unwrap();
    cli(&f, &second);
    cli(
        &f,
        &[
            "review",
            ".",
            "--base",
            "base",
            "--head",
            "head",
            "--out",
            "out",
            "--captions",
            "cache",
        ],
    );
    let [record]: [_; 1] = fs::read_dir(f.file("cache/agents"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let record: Value = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
    assert_eq!(
        record,
        json!({"command":["sh","agent.sh"],"meta":{"model":"second"}})
    );
    let data = page_data(&f);
    assert_eq!(data["captions"].as_object().unwrap().len(), 1);
    assert_eq!(data["captions"]["1"]["agent"], "sh agent.sh");
    assert_eq!(data["captions"]["1"]["caption"]["summary"], "CLI result");
    artifact(&f.file("head"), "photo", "Another label", b"Updated");
    cli(
        &f,
        &[
            "review",
            ".",
            "--base",
            "base",
            "--head",
            "head",
            "--out",
            "out",
            "--captions",
            "cache",
        ],
    );
    assert_eq!(page_data(&f)["captions"], json!({}));
}

#[cfg(unix)]
#[test]
fn captions_only_a_pair_that_both_sides_reached_and_that_changed() {
    let f = two_opens();
    let paths = two_open_paths(&arrival("home"), &arrival("photo"));
    trace(&f, &f.file("base"), "Same", &paths);
    let paths = two_open_paths(&arrival("photo"), &arrival("photo"));
    trace(&f, &f.file("head"), "Same", &paths);
    fs::write(
        f.file("agent.sh"),
        include_str!("../fixtures/caption-agent.sh"),
    )
    .unwrap();
    cli(
        &f,
        &[
            "caption",
            ".",
            "--base",
            "base",
            "--head",
            "head",
            "--agent",
            "sh agent.sh",
            "--cache",
            "cache",
        ],
    );
    assert!(!f.file("calls").exists());
    cli(
        &f,
        &[
            "review",
            ".",
            "--base",
            "base",
            "--head",
            "head",
            "--out",
            "out",
            "--captions",
            "cache",
        ],
    );
    let data = page_data(&f);
    assert_eq!(data["captions"], json!({}));
    let photo = data["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "library/photo")
        .unwrap();
    assert_eq!(photo["difference"]["status"], "changed");
    assert_eq!(photo["difference"]["one_sided"], 1);
    assert_eq!(photo["difference"]["paired"], false);
    assert_eq!(data["head"]["mask"], json!([]));
}

#[cfg(unix)]
#[test]
fn default_caption_session_disables_tools_and_settings_sources() {
    use std::os::unix::fs::PermissionsExt;

    let f = flows();
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    trace(&f, &f.file("base"), "Old", &paths);
    trace(&f, &f.file("head"), "New", &paths);
    let npx = f.file("npx");
    fs::write(
        &npx,
        concat!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" > npx-args\n",
            include_str!("../fixtures/caption-agent.sh")
        ),
    )
    .unwrap();
    fs::set_permissions(npx, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_flowreview"))
        .current_dir(f.dir())
        .env("PATH", format!("{}:/usr/bin:/bin", f.dir().display()))
        .args([
            "caption", ".", "--base", "base", "--head", "head", "--cache", "cache",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read_to_string(f.file("npx-args")).unwrap(),
        "-y @agentclientprotocol/claude-agent-acp@0.116.0\n"
    );
    let session: Value = serde_json::from_slice(&fs::read(f.file("sessions")).unwrap()).unwrap();
    assert_eq!(session["method"], "session/new");
    assert_eq!(session["params"]["mcpServers"], json!([]));
    assert_eq!(
        session["params"]["_meta"],
        json!({"claudeCode":{"options":{"tools":[],"settingSources":[]}}})
    );
}

const SETTINGS: &str = "
context: settings
title: Settings
entries: {options: {via: library/home}}
states:
  options: {title: Options, identify: {all: [options]}}
";

fn paths_into_settings() -> [Value; 2] {
    let mut bridge = path(&[step(
        "Preferences",
        "options",
        &json!({"outcome":{"kind":"not_run"}}),
    )]);
    bridge["id"] = "p02".into();
    bridge["steps"][0]["edge"]["to"] = "settings/options".into();
    [path(&[step("Open", "photo", &arrival("photo"))]), bridge]
}

#[test]
fn review_refuses_profiles_captured_over_different_contexts() {
    let library =
        format!("{FLOW}  - {{from: home, to: settings/options, name: Preferences, do: []}}\n");
    let f = Flows::with(&[("library.yaml", &library), ("settings.yaml", SETTINGS)]);
    let paths = paths_into_settings();
    for (dir, profile) in [
        ("base", "phone"),
        ("head", "phone"),
        ("old", "mac"),
        ("new", "mac"),
    ] {
        profile_trace(&f, &f.file(dir), profile, "Photo", &paths);
    }
    for dir in ["old", "new"] {
        let file = f.file(dir).join("trace.json");
        let mut trace: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        trace["plan_digest"] = f.plan_digest("mac", Some("library")).into();
        fs::write(&file, trace.to_string()).unwrap();
    }
    cli(
        &f,
        &[
            "review",
            ".",
            "--base",
            "old",
            "--head",
            "new",
            "--out",
            "library-only",
        ],
    );
    let run = cli_output(
        &f,
        &[
            "review", ".", "--base", "base", "--base", "old", "--head", "head", "--head", "new",
            "--out", "out",
        ],
    );
    assert_eq!(run.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("profiles mac and phone were captured over different contexts"),
        "{stderr}"
    );
    assert!(!f.file("out").exists());
}

#[test]
fn unplanned_contexts_are_not_differences_but_planned_unreached_items_are() {
    let f = fixture_flows(true, FAILURE_LAUNCH);
    let paths = [path(&[step(
        "Open",
        "photo",
        &json!({"outcome":{"kind":"not_run"}}),
    )])];
    for dir in ["base", "head"] {
        trace(&f, &f.file(dir), "Same", &paths);
        let file = f.file(dir).join("trace.json");
        let mut trace: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        trace["plan_digest"] = f.plan_digest("phone", Some("library")).into();
        fs::write(&file, trace.to_string()).unwrap();
    }
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    let contexts = &data["contexts"];
    assert_eq!(contexts[0]["id"], "library");
    assert_eq!(contexts[0]["planned"], true);
    assert_eq!(contexts[0]["differences"], 2);
    assert_eq!(contexts[1]["id"], "second");
    assert_eq!(contexts[1]["planned"], false);
    assert_eq!(contexts[1]["differences"], 0);
    assert_eq!(data["map"]["nodes"], json!({}));
}

#[test]
fn context_map_counts_outgoing_edges_and_links_external_states() {
    let library =
        format!("{FLOW}  - {{from: home, to: settings/options, name: Preferences, do: []}}\n");
    let f = Flows::with(&[("library.yaml", &library), ("settings.yaml", SETTINGS)]);
    let paths = paths_into_settings();
    trace(&f, &f.file("base"), "Old", &paths);
    trace(&f, &f.file("head"), "New", &paths);
    let old = Flows::with(&[("library.yaml", &FLOW.replace("photo", "archived"))]);
    cli(
        &f,
        &[
            "review",
            ".",
            "--base",
            "base",
            "--head",
            "head",
            "--base-flows",
            old.dir().to_str().unwrap(),
            "--out",
            "out",
        ],
    );
    let data = page_data(&f);
    assert_eq!(data["map"]["links"].as_array().unwrap().len(), 1);
    let bridge = &data["map"]["links"][0];
    assert_eq!(bridge["from"], 0);
    assert_eq!(bridge["to"], 1);
    assert_eq!(
        data["edges"][usize::try_from(bridge["id"].as_u64().unwrap()).unwrap()]["key"]["name"],
        "Preferences"
    );
    assert_eq!(data["contexts"][0]["differences"], 5);
    assert_eq!(data["contexts"][1]["differences"], 1);
    assert_eq!(
        data["contexts"][1]["graph"]["nodes"]
            .as_object()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(data["contexts"][1]["graph"]["links"][0]["id"], bridge["id"]);
}

#[test]
fn failed_checks_survive_identical_screenshots_and_profiles_must_match() {
    let f = Flows::with(&[(
        "library.yaml",
        &FLOW.replace(
            "identify: {all: [photo]}",
            "identify: {all: [photo]}, expect: [{id: {prefix: pho}, selected: true}]",
        ),
    )]);
    let spec = f.load();
    let (base, head) = (f.file("base"), f.file("head"));
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    trace(&f, &base, "Same", &paths);
    trace(&f, &head, "Same", &paths);
    let r = compare(&spec, &base, &head, None).unwrap();
    assert_eq!(state(&r, "photo"), Status::Same);
    assert!(!r.head.checks[1].passed);
    assert_eq!(
        serde_json::to_value(&r.head.checks[1].failed_expectations).unwrap(),
        serde_json::json!([{"id": {"prefix": "pho"}, "selected": true}])
    );
    let file = head.join("trace.json");
    let mut metadata: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    metadata["provenance"]["profile"] = "mac".into();
    metadata["plan_digest"] = f.plan_digest("mac", None).into();
    fs::write(&file, metadata.to_string()).unwrap();
    assert!(
        compare(&spec, &base, &head, None)
            .unwrap_err()
            .to_string()
            .contains("different profiles")
    );
    metadata["provenance"]["profile"] = "phone".into();
    metadata["plan_digest"] = "another plan".into();
    fs::write(&file, metadata.to_string()).unwrap();
    assert!(
        compare(&spec, &base, &head, None)
            .unwrap_err()
            .to_string()
            .contains("captured from other flows and must be captured again")
    );
}

fn json_block(html: &str, id: &str) -> Value {
    let payload = html
        .split_once(&format!("<script type=\"application/json\" id=\"{id}\">"))
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    serde_json::from_str(payload).unwrap()
}

fn jpeg_dimensions(jpeg: &[u8]) -> (u16, u16) {
    let mut offset = 2;
    loop {
        assert_eq!(jpeg[offset], 0xFF);
        if matches!(jpeg[offset + 1], 0xC0 | 0xC2) {
            return (
                u16::from_be_bytes([jpeg[offset + 7], jpeg[offset + 8]]),
                u16::from_be_bytes([jpeg[offset + 5], jpeg[offset + 6]]),
            );
        }
        let length = usize::from(u16::from_be_bytes([jpeg[offset + 2], jpeg[offset + 3]]));
        offset += 2 + length;
    }
}

#[test]
fn jpeg_scales_odd_dimensions_and_keeps_one_pixel_images() {
    let size = |(width, height): (usize, usize), percent| {
        let png = rgb((width, height), &vec![0; width * height * 3]);
        let compression = Compression {
            percent,
            quality: 80,
        };
        jpeg_dimensions(&jpeg(&png, compression).unwrap())
    };
    assert_eq!(size((3, 5), 50), (2, 3));
    assert_eq!(size((4, 2), 50), (2, 1));
    assert_eq!(size((8, 12), 75), (6, 9));
    assert_eq!(size((8, 12), 100), (8, 12));
    assert_eq!(size((1, 1), 25), (1, 1));
}

fn base64_decode(text: &str) -> Vec<u8> {
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let (mut bits, mut count, mut out) = (0usize, 0, Vec::new());
    for value in text.chars().map_while(|c| alphabet.find(c)) {
        bits = bits << 6 | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push(u8::try_from(bits >> count & 0xFF).unwrap());
        }
        bits &= 0xFFFF;
    }
    out
}

fn noise(size: usize, seed: u32) -> Vec<u8> {
    let mut value = seed;
    let samples: Vec<_> = (0..size * size * 3)
        .map(|_| {
            value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            value.to_be_bytes()[0]
        })
        .collect();
    rgb((size, size), &samples)
}

#[test]
fn pages_keep_changed_screens_sharpest_and_shrink_images_to_fit_the_limit() {
    let f = photo_traces();
    for side in ["base", "head"] {
        fs::write(f.file(&format!("{side}/home.png")), noise(80, 1)).unwrap();
    }
    screenshot_pair(&f, &noise(80, 2), &noise(80, 3));
    let review = compare(&f.load(), &f.file("base"), &f.file("head"), None).unwrap();
    let reviews = [review];
    let write = |name: &str, limit| {
        let dir = f.file(name);
        write_page(
            &reviews,
            &f.file("out"),
            None,
            Some(Pages { dir: &dir, limit }),
        )
        .unwrap();
        fs::read_to_string(dir.join("phone.html")).unwrap()
    };
    let widths = |html: &str| {
        let data = json_block(html, "data");
        let images = json_block(html, "images");
        let width = |side: &str, check: &str| {
            let url = data["profiles"][0][side]["shots"][check].as_str().unwrap();
            let encoded = images[url].as_str().unwrap().split_once(',').unwrap().1;
            jpeg_dimensions(&base64_decode(encoded)).0
        };
        [width("head", "0"), width("base", "1"), width("head", "1")]
    };
    let roomy = write("roomy", usize::MAX);
    assert_eq!(widths(&roomy), [60, 80, 80]);
    let limit = roomy.len() - 1;
    let tight = write("tight", limit);
    assert_eq!(widths(&tight), [40, 80, 80]);
    assert!(tight.len() <= limit);
    let [same, base, head] = widths(&write("smallest", 0));
    assert!(same < base && base == head && head < 40);
}

#[test]
fn both_sides_of_a_pair_share_one_scale() {
    let f = photo_traces();
    set_tolerance(&f, 2);
    let gray = |value| rgb((80, 80), &vec![value; 80 * 80 * 3]);
    let shared = gray(100);
    fs::write(f.file("base/home.png"), &shared).unwrap();
    fs::write(f.file("head/home.png"), gray(101)).unwrap();
    screenshot_pair(&f, &shared, &gray(200));
    let review = compare(&f.load(), &f.file("base"), &f.file("head"), None).unwrap();
    let dir = f.file("pages");
    let pages = Pages {
        dir: &dir,
        limit: usize::MAX,
    };
    write_page(&[review], &f.file("out"), None, Some(pages)).unwrap();
    let images = json_block(
        &fs::read_to_string(dir.join("phone.html")).unwrap(),
        "images",
    );
    for image in images.as_object().unwrap().values() {
        let encoded = image.as_str().unwrap().split_once(',').unwrap().1;
        assert_eq!(jpeg_dimensions(&base64_decode(encoded)).0, 80);
    }
}

#[test]
fn a_visible_change_represents_a_state_over_an_earlier_tree_only_change() {
    let f = two_opens();
    let paths = two_open_paths(&arrival("photo"), &arrival("other"));
    for (side, label, other) in [("base", "Before", 0), ("head", "After", 200)] {
        let dir = f.file(side);
        trace(&f, &dir, label, &paths);
        artifact(&dir, "photo", label, &rgb((1, 1), &[1, 2, 3]));
        artifact(&dir, "other", "Same", &rgb((1, 1), &[other, 0, 0]));
        fs::write(
            dir.join("other.json"),
            json!({"root": element("photo", "Same"), "probes": []}).to_string(),
        )
        .unwrap();
    }
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    let photo = data["states"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "library/photo")
        .unwrap();
    assert_eq!(photo["difference"]["head"], 4);
    assert_eq!(photo["difference"]["changed"], 2);
    assert_eq!(data["areas"]["4"]["pixels"], 1);
}

#[test]
fn an_unsettled_visible_change_represents_a_state_over_a_tree_only_change() {
    let f = two_opens();
    let mut moving = arrival("other");
    moving["snapshot"]["settled"] = false.into();
    let paths = two_open_paths(&arrival("photo"), &moving);
    for (side, label, value) in [("base", "Before", 0), ("head", "After", 200)] {
        let dir = f.file(side);
        trace(&f, &dir, label, &paths);
        fs::write(dir.join("photo.png"), rgb((1, 1), &[1, 2, 3])).unwrap();
        fs::write(dir.join("other.png"), rgb((1, 1), &[value, 0, 0])).unwrap();
        fs::copy(dir.join("photo.json"), dir.join("other.json")).unwrap();
    }
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    let states = data["states"].as_array().unwrap();
    let photo = states.iter().find(|s| s["id"] == "library/photo").unwrap();
    assert_eq!(photo["difference"]["status"], "changed");
    assert_eq!(photo["difference"]["head"], 4);
}

#[test]
fn a_settled_change_represents_a_state_over_an_earlier_unsettled_frame() {
    let f = two_opens();
    let mut moving = arrival("photo");
    moving["snapshot"]["settled"] = false.into();
    let paths = two_open_paths(&moving, &arrival("other"));
    for (side, value) in [("base", 0), ("head", 200)] {
        let dir = f.file(side);
        trace(&f, &dir, "Same", &paths);
        for name in ["photo", "other"] {
            fs::write(dir.join(format!("{name}.png")), rgb((1, 1), &[value, 0, 0])).unwrap();
        }
        fs::copy(dir.join("photo.json"), dir.join("other.json")).unwrap();
    }
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    let states = data["states"].as_array().unwrap();
    let photo = states.iter().find(|s| s["id"] == "library/photo").unwrap();
    assert_eq!(photo["difference"]["status"], "changed");
    assert_eq!(photo["difference"]["head"], 4);
}

#[test]
fn a_position_that_one_side_never_reached_represents_a_state_over_a_tree_only_change() {
    let f = two_opens();
    let photo = arrival("photo");
    for (side, label, second) in [
        ("base", "Before", photo.clone()),
        ("head", "After", not_run()),
    ] {
        let dir = f.file(side);
        trace(&f, &dir, label, &two_open_paths(&photo, &second));
        fs::write(dir.join("photo.png"), rgb((1, 1), &[1, 2, 3])).unwrap();
    }
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    let states = data["states"].as_array().unwrap();
    let photo = states.iter().find(|s| s["id"] == "library/photo").unwrap();
    let difference = &photo["difference"];
    assert_eq!(difference["status"], "changed");
    assert_eq!(difference["changed"], 1);
    assert_eq!(difference["base"], 4);
    assert_eq!(difference["paired"], false);
    assert_eq!(difference["changes"][0]["after"], "After");
}

#[test]
fn a_state_shown_by_a_one_sided_position_gets_no_caption() {
    let f = two_opens();
    let photo = arrival("photo");
    for (side, label, second) in [
        ("base", "Before", photo.clone()),
        ("head", "After", not_run()),
    ] {
        trace(&f, &f.file(side), label, &two_open_paths(&photo, &second));
        fs::write(f.file(side).join("photo.png"), rgb((1, 1), &[1, 2, 3])).unwrap();
    }
    let sides = [".", "--base", "base", "--head", "head"];
    let caption = ["--agent", "sh missing-agent.sh", "--cache", "cache"];
    cli(&f, &[&["caption"][..], &sides, &caption].concat());
    let review = ["--out", "out", "--captions", "cache"];
    cli(&f, &[&["review"][..], &sides, &review].concat());
    assert_eq!(page_data(&f)["captions"], json!({}));
}

fn repeats(home: [(Value, u8); 2], photo: [(Value, u8); 2]) -> Value {
    let f = photo_traces();
    write_screens(&f, home, photo);
    repeats_of(&f)
}

fn write_screens(f: &Flows, home: [(Value, u8); 2], photo: [(Value, u8); 2]) {
    for (id, sides) in [("home", home), ("photo", photo)] {
        for (side, (root, sample)) in ["base", "head"].into_iter().zip(sides) {
            let dir = f.file(side);
            artifact(&dir, id, "", &rgb((1, 1), &[sample, 0, 0]));
            let tree = json!({"root": root, "probes": []}).to_string();
            fs::write(dir.join(format!("{id}.json")), tree).unwrap();
        }
    }
}

fn repeats_of(f: &Flows) -> Value {
    cli(f, REVIEW_ARGS);
    let data = page_data(f);
    let id = |key: &str| {
        let index: usize = key.strip_prefix('s').unwrap().parse().unwrap();
        data["states"][index]["id"].clone()
    };
    let repeats = data["repeats"].as_object().unwrap();
    repeats
        .iter()
        .map(|(key, lead)| (id(key), id(lead.as_str().unwrap())))
        .map(|(screen, lead)| (screen.as_str().unwrap().to_owned(), lead))
        .collect()
}

fn with_children(mut root: Value, children: &[Value]) -> Value {
    root["children"] = json!(children);
    root
}

fn relabeled(id: &str) -> [(Value, u8); 2] {
    [(element(id, "Before"), 0), (element(id, "After"), 200)]
}

#[test]
fn a_screen_repeats_the_one_that_shows_all_its_changes() {
    let badge = unnamed(element("", "New"));
    let home = [
        (element("home", "Before"), 0),
        (element("home", "After"), 200),
    ];
    let photo = [
        (element("photo", "Before"), 0),
        (with_children(element("photo", "After"), &[badge]), 200),
    ];
    assert_eq!(
        repeats(home, photo),
        json!({"library/home": "library/photo"})
    );
}

#[test]
fn a_moved_element_does_not_keep_a_screen_from_repeating_another() {
    let relabeled = |id: &str, width: u32| {
        let mut after = element(id, "After");
        after["frame"]["width"] = width.into();
        [(element(id, "Before"), 0), (after, 200)]
    };
    assert_eq!(
        repeats(relabeled("home", 2), relabeled("photo", 3)),
        json!({"library/photo": "library/home"})
    );
}

#[test]
fn a_screen_with_a_change_of_its_own_repeats_no_other() {
    let with_badge = |id: &str, label: &str| {
        let after = with_children(element(id, "After"), &[unnamed(element("", label))]);
        [(element(id, "Before"), 0), (after, 200)]
    };
    let overlapping = repeats(with_badge("home", "New"), with_badge("photo", "Old"));
    assert_eq!(overlapping, json!({}));

    let shown = relabeled("photo");
    let own_text = [
        (element("home", "Before"), 0),
        (element("home", "Other"), 200),
    ];
    assert_eq!(repeats(own_text, shown.clone()), json!({}));

    let mut wide = element("home", "Home");
    wide["frame"]["width"] = 2.into();
    let frame_only = [(element("home", "Home"), 0), (wide, 200)];
    assert_eq!(repeats(frame_only, shown.clone()), json!({}));

    let same_pixels = [
        (element("home", "Before"), 0),
        (element("home", "After"), 0),
    ];
    assert_eq!(repeats(same_pixels, shown), json!({}));

    let disabled = |id: &str| {
        let mut off = element(id, "Same");
        off["enabled"] = false.into();
        [(element(id, "Same"), 0), (off, 200)]
    };
    assert_eq!(repeats(disabled("home"), disabled("photo")), json!({}));
}

#[test]
fn a_second_copy_of_an_added_control_is_a_change_of_its_own() {
    let retry = unnamed(element("", "Retry"));
    let added = |id: &str, count: usize| {
        let after = with_children(element(id, "Same"), &vec![retry.clone(); count]);
        [(element(id, "Same"), 0), (after, 200)]
    };
    assert_eq!(
        repeats(added("home", 1), added("photo", 2)),
        json!({"library/home": "library/photo"})
    );
    assert_eq!(
        repeats(added("home", 2), added("photo", 2)),
        json!({"library/photo": "library/home"})
    );

    let mut more = added("home", 1);
    more[1].0["label"] = "After".into();
    let badge = unnamed(element("", "New"));
    more[1].0["children"].as_array_mut().unwrap().push(badge);
    assert_eq!(repeats(more, added("photo", 2)), json!({}));
}

#[test]
fn a_screen_with_more_changed_regions_repeats_no_other() {
    let f = photo_traces();
    write_screens(&f, relabeled("home"), relabeled("photo"));
    let picture = |changed: &[usize]| {
        let mut samples = vec![0; 100 * 100 * 3];
        for pixel in changed {
            samples[pixel * 3] = 200;
        }
        rgb((100, 100), &samples)
    };
    for id in ["home", "photo"] {
        fs::write(f.file(&format!("base/{id}.png")), picture(&[])).unwrap();
        fs::write(f.file(&format!("head/{id}.png")), picture(&[0])).unwrap();
    }
    assert_eq!(repeats_of(&f), json!({"library/photo": "library/home"}));
    fs::write(f.file("head/photo.png"), picture(&[0, 9999])).unwrap();
    assert_eq!(repeats_of(&f), json!({}));
}

#[test]
fn a_resized_screenshot_repeats_no_other() {
    let f = photo_traces();
    let mut home = relabeled("home");
    home[1].1 = 0;
    write_screens(&f, home, relabeled("photo"));
    fs::write(f.file("head/photo.png"), rgb((1, 2), &[0; 6])).unwrap();
    assert_eq!(repeats_of(&f), json!({}));
    fs::write(f.file("head/home.png"), rgb((1, 2), &[0; 6])).unwrap();
    assert_eq!(repeats_of(&f), json!({}));
}

#[test]
fn a_screen_that_one_side_misses_on_some_path_repeats_no_other() {
    let f = two_opens();
    let photo = arrival("photo");
    let mut other_paths = Vec::new();
    for (side, second) in [("base", photo.clone()), ("head", not_run())] {
        let paths = two_open_paths(&photo, &second);
        trace(&f, &f.file(side), "Same", &paths);
        other_paths.push(two_open_paths(&photo, &photo));
    }
    write_screens(&f, relabeled("home"), relabeled("photo"));
    assert_eq!(repeats_of(&f), json!({}));
    for (side, paths) in ["base", "head"].into_iter().zip(&other_paths) {
        trace(&f, &f.file(side), "Same", paths);
    }
    write_screens(&f, relabeled("home"), relabeled("photo"));
    assert_eq!(repeats_of(&f), json!({"library/photo": "library/home"}));
}

#[test]
fn page_outlines_changed_regions_and_lists_each_changed_screen_once() {
    let f = photo_traces();
    set_tolerance(&f, 2);
    let base = vec![100; 100 * 100 * 3];
    let mut head = base.clone();
    for (x, y, value) in [(10, 10, 103), (11, 11, 200), (90, 80, 0), (50, 50, 102)] {
        head[(y * 100 + x) * 3] = value;
    }
    screenshot_pair(&f, &rgb((100, 100), &base), &rgb((100, 100), &head));
    cli(&f, REVIEW_ARGS);
    let data = page_data(&f);
    assert_eq!(data["to_review"], json!(["s1"]));
    assert_eq!(
        data["areas"],
        json!({"1": {"width": 100, "height": 100, "pixels": 3, "regions": [
            {"left": 10, "top": 10, "right": 12, "bottom": 12},
            {"left": 90, "top": 80, "right": 92, "bottom": 82},
        ]}})
    );
}

#[test]
fn base64_encodes_known_vectors_with_every_padding() {
    let vectors: [(&[u8], &str); 7] = [
        (b"", ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
    ];
    for (input, encoded) in vectors {
        assert_eq!(flowreview::base64::encode(input), encoded);
    }
}

#[test]
fn viewer_source_cannot_close_its_script_tag() {
    let source =
        fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/viewer/review.js")).unwrap();
    assert!(!source.contains("</script"));
}

#[test]
fn review_without_pages_keeps_the_out_page_inline() {
    let f = profile_traces();
    cli(&f, REVIEW_ARGS);
    let html = fs::read_to_string(f.file("out/index.html")).unwrap();
    assert!(html.contains("<script>"));
    assert!(!html.contains("id=\"images\""));
    assert!(!f.file("pages").exists());
}

#[test]
fn review_pages_write_one_self_contained_page_per_profile() {
    let f = profile_traces();
    for (dir, photo) in [("base", 100), ("head", 102), ("old", 100), ("new", 101)] {
        let dir = f.file(dir);
        fs::write(dir.join("home.png"), rgb((1, 1), &[0, 0, 0])).unwrap();
        fs::write(dir.join("photo.png"), rgb((1, 1), &[photo, 0, 0])).unwrap();
    }
    let mut args = vec![
        "review", ".", "--base", "base", "--base", "old", "--head", "head", "--head", "new",
        "--out", "out",
    ];
    args.extend(["--pages", "pages"]);
    cli(&f, &args);
    for id in ["phone", "mac"] {
        let html = fs::read_to_string(f.file(&format!("pages/{id}.html"))).unwrap();
        let data = json_block(&html, "data");
        assert_eq!(data["profiles"].as_array().unwrap().len(), 1);
        assert_eq!(data["profiles"][0]["id"], id);
        let images = json_block(&html, "images");
        let images = images.as_object().unwrap();
        let mut keys = BTreeSet::new();
        for side in ["base", "head"] {
            for url in data["profiles"][0][side]["shots"]
                .as_object()
                .unwrap()
                .values()
            {
                keys.insert(url.as_str().unwrap());
            }
        }
        assert_eq!(images.len(), keys.len());
        for (key, value) in images {
            assert!(keys.contains(key.as_str()));
            assert!(
                value
                    .as_str()
                    .unwrap()
                    .starts_with("data:image/jpeg;base64,")
            );
        }
        assert_eq!(html.matches("data:image/jpeg;base64,").count(), keys.len());
        assert!(!html.contains("<script>"));
        assert!(html.contains("id=\"viewer\""));
        assert!(html.contains("onerror="));
        assert!(!html.contains("src=\"shots/"));
    }
}

#[test]
fn review_pages_escape_hostile_labels() {
    let f = flows();
    let paths = [path(&[step("Open", "photo", &arrival("photo"))])];
    let hostile = "</script><img src=x onerror='alert(1)'>&";
    trace(&f, &f.file("base"), "Original", &paths);
    trace(&f, &f.file("head"), hostile, &paths);
    for side in ["base", "head"] {
        let dir = f.file(side);
        fs::write(dir.join("home.png"), rgb((1, 1), &[0, 0, 0])).unwrap();
        fs::write(dir.join("photo.png"), rgb((1, 1), &[1, 2, 3])).unwrap();
    }
    let mut args = REVIEW_ARGS.to_vec();
    args.extend(["--pages", "pages"]);
    cli(&f, &args);
    let html = fs::read_to_string(f.file("pages/phone.html")).unwrap();
    assert!(!html.contains("</script><img"));
    assert!(!html.contains("<img src=x"));
    assert!(html.contains("\\u003c/script\\u003e"));
}
