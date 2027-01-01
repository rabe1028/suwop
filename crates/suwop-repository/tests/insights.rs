#[path = "fixtures/catalog.rs"]
mod catalog_fixture;

use catalog_fixture::{model, state};
use serde_json::{Value, json};
use std::path::Path;
use suwop_core::local_store::{Request, dispatch};
use suwop_core::{
    analysis::AnalysisBudget,
    app::CatalogFixture,
    domain::{AppleVisibility, Provider},
    protection::PersistentProtectedEntry,
};
use suwop_repository::analysis_store::Store;
use suwop_repository::{Catalog, ScanEnd};

type Test = Result<(), Box<dyn std::error::Error>>;

fn scan(root: &Path, library: &CatalogFixture) -> Test {
    Catalog::open(root)?.write(|tx| {
        tx.put_connections(library)?;
        for snapshot in &library.snapshots {
            let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
            let scan = tx.begin_scan(scope)?;
            tx.scan_batch(scan, &snapshot.assets, &[])?;
            let end = ScanEnd::Full {
                access: snapshot.access,
                scanned_at: 0.,
                token: None,
            };
            while !tx.finish_scan(scan, &end)?.finished {}
        }
        for row in &library.protected_entries {
            tx.fixture_journal(row)?;
        }
        Ok(())
    })?;
    Ok(())
}

fn ask(root: &Path, command: &Value) -> Result<Value, Box<dyn std::error::Error>> {
    let request = json!({"root": root, "command": command}).to_string();
    Ok(dispatch(Request::decode(&request)?)?)
}

/// Four Apple photos, of which one is hidden and one is protected, and one on Amazon.
fn library() -> CatalogFixture {
    let mut library = state(4);
    library.snapshots[0].assets[1].apple_visibility = AppleVisibility::Hidden;
    library.protected_entries.push(PersistentProtectedEntry {
        id: "abababab-0000-4000-8000-000000000000".into(),
        key: library.snapshots[0].assets[2].key.clone(),
    });
    let mut amazon = state(1).snapshots.remove(0);
    amazon.provider = Provider::Amazon;
    amazon.assets[0].key.provider = Provider::Amazon;
    library.snapshots.push(amazon);
    library
}

#[test]
fn a_worker_takes_photos_and_returns_findings_over_the_wire() -> Test {
    let root = tempfile::tempdir()?;
    let root = root.path();
    let store = Store::open(root)?;
    let library = library();
    scan(root, &library)?;

    let pending = json!({"type": "pendingInsights", "kind": "text", "version": 1, "limit": 32});
    let page = ask(root, &pending)?;
    let assets = page["assets"].as_array().ok_or("a list")?;
    let offered = assets
        .iter()
        .map(|asset| asset["key"]["assetID"].as_str())
        .collect::<Vec<_>>();
    assert_eq!(offered, [Some("0"), Some("3")]);
    assert_eq!(page["next"], Value::Null);

    let mut results = vec![
        json!({"key": assets[0]["key"], "revision": assets[0]["revision"],
            "outcome": {"type": "text", "data": {"text": "領収書"}}}),
        json!({"key": assets[1]["key"], "revision": assets[1]["revision"],
            "outcome": {"type": "failed", "data": {"kind": "text", "reason": "timeout"}}}),
    ];
    for refused in [
        &library.snapshots[0].assets[1],
        &library.snapshots[0].assets[2],
        &library.snapshots[1].assets[0],
    ] {
        results.push(json!({"key": refused.key, "revision": refused.revision,
            "outcome": {"type": "text", "data": {"text": "秘密"}}}));
    }
    let submit = json!({"type": "submitInsights", "version": 1, "results": results});
    assert_eq!(ask(root, &submit)?, json!({"saved": 2, "stale": 3}));

    let progress = json!({"type": "insightProgress", "kind": "text", "version": 1});
    assert_eq!(
        ask(root, &progress)?,
        json!({"pending": 0, "done": 1, "failed": 1})
    );
    let retry = json!({"type": "retryFailedInsights", "kind": "text"});
    assert_eq!(ask(root, &retry)?, json!(1));
    let next = ask(root, &pending)?;
    assert_eq!(next["assets"][0]["key"]["assetID"], "3");
    drop(store);
    Ok(())
}

#[test]
fn findings_survive_a_scan_and_leave_the_vector_jobs_alone() -> Test {
    let root = tempfile::tempdir()?;
    let root = root.path();
    let mut store = Store::open(root)?;
    let library = state(2);
    scan(root, &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let jobs = store.pending(&key, 32)?.len();
    let asset = &library.snapshots[0].assets[0];
    let submit = json!({"type": "submitInsights", "version": 1, "results": [
        {"key": asset.key, "revision": asset.revision, "outcome":
            {"type": "scene", "data": {"labels": ["receipts"], "words": ["海"]}}}]});
    assert_eq!(ask(root, &submit)?, json!({"saved": 1, "stale": 0}));
    scan(root, &library)?;
    let progress = json!({"type": "insightProgress", "kind": "scene", "version": 1});
    assert_eq!(
        ask(root, &progress)?,
        json!({"pending": 1, "done": 1, "failed": 0})
    );
    assert_eq!((jobs, store.pending(&key, 32)?.len()), (2, 2));
    Ok(())
}
