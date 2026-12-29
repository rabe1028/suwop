#[path = "fixtures/catalog.rs"]
mod catalog_fixture;

use catalog_fixture::{model, state};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use suwop_core::{
    analysis::{AnalysisBudget, EmbeddingInput},
    app::CatalogFixture,
    domain::{AppleVisibility, AssetKey, Provider, ScanAccess},
};
use suwop_local_store::{Command, Request, Store, dispatch, wake};
type Result = std::result::Result<(), Box<dyn std::error::Error>>;
fn seed(root: &Path, state: &CatalogFixture) -> Result {
    use suwop_catalog::{Catalog, ScanEnd};
    let db = Catalog::open(root)?;
    db.write(|tx| {
        tx.put_connections(state)?;
        for snapshot in &state.snapshots {
            let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
            if snapshot.access == ScanAccess::Unavailable {
                tx.fixture_snapshot(snapshot)?;
                continue;
            }
            let Some(scanned_at) = snapshot.scanned_at else {
                continue;
            };
            let scan = tx.begin_scan(scope)?;
            for batch in snapshot.assets.chunks(256) {
                tx.scan_batch(scan, batch, &[])?;
            }
            let end = ScanEnd::Full {
                access: snapshot.access,
                scanned_at,
                token: None,
            };
            while !tx.finish_scan(scan, &end)?.finished {}
        }
        for row in &state.protected_entries {
            if tx
                .read()
                .journal::<suwop_core::protection::PersistentProtectedEntry>(&row.id)?
                .is_none()
            {
                tx.fixture_journal(row)?;
            }
        }
        for row in &state.immich_visibility_operations {
            tx.fixture_journal(row)?;
        }
        for row in &state.immich_live_operations {
            tx.fixture_journal(row)?;
        }
        Ok(())
    })?;
    Ok(())
}

fn asset_count(root: &Path) -> rusqlite::Result<i64> {
    let db = rusqlite::Connection::open(root.join("catalog.sqlite3"))?;
    db.query_row("SELECT count(*) FROM asset", [], |r| r.get(0))
}

#[test]
fn analysis_identity_survives_a_limited_scan_and_reinsertion() -> Result {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path())?;
    let full = state(1);
    let original = &full.snapshots[0].assets[0];
    seed(root.path(), &full)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let identity = || {
        db.query_row("SELECT pk, analysis_id FROM asset", [], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })
    };
    let (pk, id) = identity()?;
    store.validate_embedding_input(original, original, None)?;
    let mut limited = state(0);
    limited.snapshots[0].access = ScanAccess::Limited;
    seed(root.path(), &limited)?;
    assert!(
        store
            .validate_embedding_input(original, original, None)
            .is_err()
    );
    seed(root.path(), &full)?;
    let (reinserted, current) = identity()?;
    assert_ne!(pk, reinserted);
    assert_eq!(id, current);
    let mut foreign = original.clone();
    foreign.key.scope = "other".into();
    assert!(
        store
            .validate_embedding_input(&foreign, &foreign, None)
            .is_err()
    );
    store.validate_embedding_input(original, original, None)?;
    Ok(())
}

#[test]
fn amazon_assets_never_enter_the_analysis_queue() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = state(1);
    let mut amazon = library.snapshots[0].clone();
    amazon.provider = Provider::Amazon;
    amazon.assets[0].key.provider = Provider::Amazon;
    library.snapshots.push(amazon);
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let jobs = store.pending(&key, 32)?;
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].asset.key.provider, Provider::Apple);
    Ok(())
}

fn supply(store: &mut Store, key: &str) -> std::result::Result<(), String> {
    loop {
        let jobs = store.pending(key, 32)?;
        if jobs.is_empty() {
            break;
        }
        let vectors = jobs
            .into_iter()
            .map(|j| EmbeddingInput {
                job_id: j.id,
                vector: vec![1.0, 0.1, 0.2, 0.3],
            })
            .collect::<Vec<_>>();
        store.submit(key, &vectors)?;
    }
    Ok(())
}
#[test]
fn model_identity_budget_and_stale_results() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(2))?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let mut other = model();
    other.version = "2".into();
    assert_ne!(key, store.register(&other, &AnalysisBudget::default())?);
    other = model();
    other.rendition = "edited".into();
    assert_ne!(key, store.register(&other, &AnalysisBudget::default())?);
    let budget = AnalysisBudget {
        working_bytes: 1,
        ..AnalysisBudget::default()
    };
    assert!(store.register(&model(), &budget).is_err());
    let jobs = store.pending(&key, 2)?;
    assert!(
        store
            .submit(
                &key,
                &[EmbeddingInput {
                    job_id: jobs[0].id.clone(),
                    vector: vec![f32::NAN; 4]
                }]
            )
            .is_err()
    );
    assert!(
        store
            .submit(
                &key,
                &[EmbeddingInput {
                    job_id: jobs[0].id.clone(),
                    vector: vec![0.0; 4]
                }]
            )
            .is_err()
    );
    let mut changed = state(2);
    changed.snapshots[0].assets[0].revision = "2".into();
    seed(root.path(), &changed)?;
    let changed_id = jobs
        .iter()
        .find(|j| j.asset.key.asset_id == "0")
        .ok_or("missing job")?
        .id
        .clone();
    assert!(
        store
            .submit(
                &key,
                &[EmbeddingInput {
                    job_id: changed_id,
                    vector: vec![1.0; 4]
                }]
            )
            .is_err()
    );
    store.pause(&key, true)?;
    assert!(store.pending(&key, 2)?.is_empty());
    store.pause(&key, false)?;
    assert_eq!(store.pending(&key, 2)?.len(), 2);
    Ok(())
}
#[test]
fn index_resume_rebuild_publication_and_pruning() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(70))?;
    let budget = AnalysisBudget {
        max_batch_rows: 32,
        ..AnalysisBudget::default()
    };
    let key = store.register(&model(), &budget)?;
    supply(&mut store, &key)?;
    assert!(store.step()?);
    assert_eq!(store.status()?[0].indexed, 32);
    store.pause(&key, true)?;
    while store.step()? {}
    drop(store);
    let mut store = Store::open(root.path())?;
    assert_eq!(store.status()?[0].indexed, 32);
    store.pause(&key, false)?;
    while store.step()? {}
    let first = store.status()?[0].active_generation;
    assert!(first.is_some());
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 5)?.len(), 5);
    store.rebuild(&key, &budget)?;
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 5)?.len(), 5);
    assert_eq!(store.prune()?, 0);
    supply(&mut store, &key)?;
    // Three new shards, then publication plus exactly one cleanup checkpoint.
    for _ in 0..4 {
        assert!(store.step()?);
    }
    assert_ne!(store.status()?[0].active_generation, first);
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM shards WHERE generation=?1",
            [first],
            |r| r.get::<_, i64>(0)
        )?,
        2
    );
    drop(store);
    let mut store = Store::open(root.path())?;
    while store.step()? {}
    // Normal scheduling reclaims old tables/jobs without an explicit Prune command.
    assert_eq!(store.prune()?, 0);
    assert_eq!(
        db.query_row("SELECT count(*) FROM generations", [], |r| r
            .get::<_, i64>(0))?,
        1
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM jobs WHERE generation=?1",
            [first],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 5)?.len(), 5);
    seed(root.path(), &state(71))?;
    while store.step()? {}
    assert_eq!(store.pending(&key, 32)?.len(), 1);
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.status()?[0].indexed, 71);
    seed(root.path(), &state(0))?;
    assert!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 5)?.is_empty());
    Ok(())
}

#[test]
fn interrupted_publication_replays_only_unfinished_shard() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(70))?;
    let budget = AnalysisBudget {
        max_batch_rows: 32,
        ..AnalysisBudget::default()
    };
    let key = store.register(&model(), &budget)?;
    supply(&mut store, &key)?;
    assert!(store.step()?);
    assert!(store.step()?);
    // Simulate a journal rolled back to before the second publication while its
    // index rows remain: replay must overwrite them, never duplicate or lose them.
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let vector = [1.0_f32, 0.1, 0.2, 0.3]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>();
    db.execute(
        "INSERT INTO embedding_vectors SELECT id,?1 FROM jobs WHERE shard=2",
        [vector],
    )?;
    db.execute("UPDATE jobs SET state='queued' WHERE shard=2", [])?;
    db.execute("UPDATE shards SET state='pending' WHERE id=2", [])?;
    drop(store);
    let mut store = Store::open(root.path())?;
    while store.step()? {}
    assert_eq!(store.status()?[0].indexed, 70);
    let count: i64 = db.query_row("SELECT count(*) FROM shards", [], |r| r.get(0))?;
    assert_eq!(count, 3);
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 100)?.len(), 70);
    Ok(())
}
#[test]
fn metadata_commit_does_not_wait_for_analysis_lock() -> Result {
    let root = tempfile::tempdir()?;
    let _store = Store::open(root.path())?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.path().join("analysis.lock"))?;
    lock.lock()?;
    seed(root.path(), &state(2))?;
    assert_eq!(asset_count(root.path())?, 2);
    Ok(())
}

#[test]
fn index_write_failure_pauses_only_analysis_and_can_resume() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(2))?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute_batch("CREATE TRIGGER fail_index BEFORE INSERT ON index_vectors BEGIN SELECT RAISE(ABORT,'/private/catalog/IMG_1234.jpg'); END;")?;
    assert!(store.step().is_err());
    assert_eq!(
        db.query_row("SELECT count(*) FROM index_vectors", [], |r| r
            .get::<_, i64>(0))?,
        0
    );
    let status = store.status()?;
    assert_eq!(status[0].state, "paused");
    assert_eq!(
        status[0].error.as_deref(),
        Some("Analysis worker step failed")
    );
    assert_eq!(
        db.query_row("SELECT error FROM generations", [], |row| row
            .get::<_, String>(0))?,
        "Analysis worker step failed"
    );
    db.execute(
        "UPDATE generations SET error='/private/catalog/IMG_1234.jpg'",
        [],
    )?;
    assert_eq!(
        store.status()?[0].error.as_deref(),
        Some("Analysis worker step failed")
    );
    seed(root.path(), &state(3))?;
    assert_eq!(asset_count(root.path())?, 3);
    db.execute_batch("DROP TRIGGER fail_index;")?;
    store.pause(&key, false)?;
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.status()?[0].indexed, 3);
    Ok(())
}

fn wait_for_worker(
    store: &Store,
    predicate: impl Fn(&suwop_core::analysis::AnalysisStatus) -> bool,
) -> Result {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let status = store.status()?;
        if predicate(&status[0]) {
            return Ok(());
        }
        assert!(
            Instant::now() < deadline,
            "Unexpected worker status: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn background_step_failure_is_visible_without_replaying_jobs() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(1))?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute_batch("CREATE TRIGGER fail_claim BEFORE INSERT ON shards BEGIN SELECT RAISE(ABORT,'/private/catalog/IMG_1234.jpg'); END;")?;

    wake(root.path())?;
    wait_for_worker(&store, |status| {
        status.error.as_deref() == Some("Analysis worker step failed")
    })?;
    db.execute_batch("DROP TRIGGER fail_claim;")?;
    std::thread::sleep(Duration::from_millis(100));
    let status = &store.status()?[0];
    assert_eq!(
        (status.state.as_str(), status.queued_vectors, status.indexed),
        ("building", 1, 0)
    );
    assert!(status.error.is_some());

    wake(root.path())?;
    wait_for_worker(&store, |status| {
        status.state == "ready" && status.indexed == 1 && status.error.is_none()
    })
}

#[test]
fn background_open_failure_is_visible_in_status() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    store.register(&model(), &AnalysisBudget::default())?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let epoch: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    db.pragma_update(None, "user_version", 999)?;

    wake(root.path())?;
    wait_for_worker(&store, |status| {
        status.error.as_deref() == Some("Analysis worker could not open catalog")
    })?;
    assert_eq!(
        dispatch(Request {
            root: root.path().display().to_string(),
            command: Command::Status,
        })
        .err()
        .as_deref(),
        Some("Unsupported local catalog version")
    );
    db.pragma_update(None, "user_version", epoch)?;
    wake(root.path())?;
    wait_for_worker(&store, |status| {
        status.state == "ready" && status.error.is_none()
    })
}

#[test]
fn sqlite_catalog_rejects_future_version_without_modification() -> Result {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path())?;
    seed(root.path(), &state(1))?;
    drop(store);
    let catalog = root.path().join("catalog.sqlite3");
    let db = rusqlite::Connection::open(&catalog)?;
    db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA user_version=999;")?;
    let before = std::fs::read(&catalog)?;

    assert_eq!(
        Store::open(root.path()).err().as_deref(),
        Some("Unsupported local catalog version")
    );
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
        999
    );
    assert_eq!(
        db.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))?,
        "delete"
    );
    assert!(std::fs::read(&catalog)? == before, "catalog bytes changed");
    Ok(())
}

#[test]
fn full_width_vectors_are_sharded_under_the_admission_limit() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(1025))?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let baseline: i64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    let mut config = model();
    config.dimensions = 512;
    let budget = AnalysisBudget::default();
    let key = store.register(&config, &budget)?;
    loop {
        let jobs = store.pending(&key, 32)?;
        if jobs.is_empty() {
            break;
        }
        let vectors = jobs
            .into_iter()
            .map(|j| EmbeddingInput {
                job_id: j.id,
                vector: vec![0.5; 512],
            })
            .collect::<Vec<_>>();
        store.submit(&key, &vectors)?;
    }
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let before: i64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    while store.step()? {}
    let after: i64 = db.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    let remaining: i64 =
        db.query_row("SELECT count(*) FROM embedding_vectors", [], |r| r.get(0))?;
    let free: i64 = db.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
    assert_eq!(remaining, 0);
    assert_eq!(free, 0);
    assert!(
        after - baseline < (before - baseline) / 2,
        "Completed vectors must release their pages"
    );
    let sizes = db
        .prepare("SELECT count(*) FROM jobs GROUP BY shard ORDER BY count(*) DESC")?
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    assert_eq!(sizes, vec![512, 512, 1]);
    assert_eq!(store.search(&key, &[0.5; 512], 10)?.len(), 10);
    Ok(())
}

#[test]
fn explicitly_skipped_media_does_not_block_publication() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(2))?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let jobs = store.pending(&key, 2)?;
    store.skip(&key, &jobs[0].id, "unsupported media")?;
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.status()?[0].skipped, 1);
    assert_eq!(store.status()?[0].indexed, 1);
    assert_eq!(store.status()?[0].state, "ready");
    Ok(())
}

#[test]
fn models_and_revisions_never_mix_in_search() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(3))?;
    let first = store.register(&model(), &AnalysisBudget::default())?;
    let mut second_model = model();
    second_model.version = "2".into();
    let second = store.register(&second_model, &AnalysisBudget::default())?;
    for (key, swap) in [(&first, false), (&second, true)] {
        let mut vectors = Vec::new();
        for job in store.pending(key, 32)? {
            let mut index = job.asset.key.asset_id.parse::<usize>()?;
            if swap && index < 2 {
                index = 1 - index;
            }
            let mut vector = vec![0.0; 4];
            vector[index] = 1.0;
            vectors.push(EmbeddingInput {
                job_id: job.id,
                vector,
            });
        }
        store.submit(key, &vectors)?;
    }
    while store.step()? {}
    assert_eq!(
        store.search(&first, &[1.0, 0.0, 0.0, 0.0], 1)?[0]
            .asset
            .asset_id,
        "0"
    );
    assert_eq!(
        store.search(&second, &[1.0, 0.0, 0.0, 0.0], 1)?[0]
            .asset
            .asset_id,
        "1"
    );
    let mut changed = state(3);
    changed.snapshots[0].assets[0].revision = "new".into();
    seed(root.path(), &changed)?;
    let hits = store.search(&first, &[1.0, 0.0, 0.0, 0.0], 3)?;
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|h| h.asset.asset_id != "0"));
    Ok(())
}

#[test]
fn missing_queued_payload_is_never_published() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(2))?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute(
        "DELETE FROM embedding_vectors WHERE job=(SELECT min(id) FROM jobs)",
        [],
    )?;
    assert!(store.step().is_err());
    assert_eq!(store.status()?[0].indexed, 0);
    assert_eq!(store.status()?[0].state, "paused");
    assert!(store.status()?[0].error.is_some());
    assert!(store.status()?[0].active_generation.is_none());
    Ok(())
}

#[test]
fn inference_pauses_durably_and_restarts_only_unfinished_photos() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(2))?;
    let initial = store.configure_inference(256, 1024 << 20)?;
    let key = initial.model_key;
    let jobs = store.pending(&key, 1)?;
    store.submit(
        &key,
        &[EmbeddingInput {
            job_id: jobs[0].id.clone(),
            vector: vec![1.0; 256],
        }],
    )?;
    store.pause_inference(&key, None)?;
    drop(store);
    let mut store = Store::open(root.path())?;
    assert!(!store.admit_inference(
        &key,
        0,
        2048 << 20,
        false,
        false,
        suwop_local_store::InferenceAdmission::Analysis
    )?);
    assert!(store.admit_inference(
        &key,
        0,
        2048 << 20,
        false,
        false,
        suwop_local_store::InferenceAdmission::Query
    )?);
    assert_eq!(store.pending(&key, 32)?.len(), 1);
    store.set_inference_budget(&key, 1536 << 20)?;
    let paused = store.inference_status(&key)?.ok_or("missing inference")?;
    assert_eq!(paused.state, "paused");
    assert_eq!(paused.budget_bytes, 1536 << 20);
    store.configure_inference(256, 1024 << 20)?;
    assert!(!store.admit_inference(
        &key,
        100 << 20,
        2048 << 20,
        false,
        true,
        suwop_local_store::InferenceAdmission::Preview
    )?);
    let after_preview = store.inference_status(&key)?.ok_or("missing inference")?;
    assert_eq!(after_preview.state, "running");
    assert!(after_preview.error.is_none());
    assert!(!store.admit_inference(
        &key,
        100 << 20,
        2048 << 20,
        false,
        true,
        suwop_local_store::InferenceAdmission::Analysis
    )?);
    assert_eq!(
        store
            .inference_status(&key)?
            .ok_or("missing inference")?
            .state,
        "paused"
    );
    assert_eq!(store.status()?[0].queued_vectors, 1);
    let second = store.configure_inference(512, 1024 << 20)?;
    assert_ne!(key, second.model_key);
    assert_eq!(store.pending(&second.model_key, 32)?.len(), 2);
    Ok(())
}

#[test]
fn protected_and_hidden_photos_never_enter_analysis_and_stale_results_fail() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = state(3);
    library.snapshots[0].assets[1].apple_visibility = suwop_core::domain::AppleVisibility::Hidden;
    library
        .protected_entries
        .push(suwop_core::protection::PersistentProtectedEntry {
            id: "abababab-0000-4000-8000-000000000000".into(),
            key: library.snapshots[0].assets[2].key.clone(),
        });
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let jobs = store.pending(&key, 32)?;
    assert_eq!(jobs.len(), 1);
    store.validate_embedding_input(&jobs[0].asset, &jobs[0].asset, None)?;
    let mut changed = jobs[0].asset.clone();
    changed.revision = "changed".into();
    assert!(
        store
            .validate_embedding_input(&jobs[0].asset, &changed, None)
            .is_err()
    );
    library.snapshots[0].assets[0].apple_visibility = suwop_core::domain::AppleVisibility::Hidden;
    seed(root.path(), &library)?;
    assert!(
        store
            .submit(
                &key,
                &[EmbeddingInput {
                    job_id: jobs[0].id.clone(),
                    vector: vec![1.0; 4]
                }]
            )
            .is_err()
    );
    assert!(store.pending(&key, 32)?.is_empty());
    assert!(
        store
            .validate_embedding_input(&jobs[0].asset, &jobs[0].asset, None)
            .is_err()
    );
    Ok(())
}

#[test]
fn inference_input_resolves_the_exact_registered_account_independently_of_active_selection()
-> Result {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path())?;
    let mut library = state(1);
    let settings = suwop_core::app::ConnectionSettings {
        address: "https://photos.example/api".into(),
        credential_id: "account-a".into(),
        allow_http: false,
    };
    let scope = "https://photos.example/api#11111111-1111-4111-8111-111111111111";
    library.snapshots[0].provider = Provider::Immich;
    library.snapshots[0].scope = scope.into();
    library.snapshots[0].assets[0].key.provider = Provider::Immich;
    library.snapshots[0].assets[0].key.scope = scope.into();
    let asset = library.snapshots[0].assets[0].clone();
    let mut other = settings.clone();
    other.credential_id = "account-b".into();
    let version = suwop_core::immich::Version {
        major: 3,
        minor: 2,
        patch: 0,
    };
    library.connection = Some(other.clone());
    library.immich_connections = vec![
        suwop_core::connections::ImmichConnection {
            scope: scope.into(),
            settings: settings.clone(),
            version: version.clone(),
        },
        suwop_core::connections::ImmichConnection {
            scope: "https://photos.example/api#33333333-3333-4333-8333-333333333333".into(),
            settings: other.clone(),
            version,
        },
    ];
    seed(root.path(), &library)?;
    store.validate_embedding_input(&asset, &asset, Some(&settings))?;
    assert!(
        store
            .validate_embedding_input(&asset, &asset, Some(&other))
            .is_err()
    );
    library.immich_connections[0].scope =
        "https://photos.example/api#22222222-2222-4222-8222-222222222222".into();
    seed(root.path(), &library)?;
    assert!(
        store
            .validate_embedding_input(&asset, &asset, Some(&settings))
            .is_err()
    );
    Ok(())
}

#[test]
fn inference_input_binds_the_current_server_and_credential_snapshot() -> Result {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path())?;
    let mut library = state(1);
    let connection = suwop_core::app::ConnectionSettings {
        address: "https://photos.example/api".into(),
        credential_id: "first-account".into(),
        allow_http: false,
    };
    let roster = |settings: &suwop_core::app::ConnectionSettings| {
        vec![suwop_core::connections::ImmichConnection {
            scope: "https://photos.example/api#user".into(),
            settings: settings.clone(),
            version: suwop_core::immich::Version {
                major: 3,
                minor: 2,
                patch: 0,
            },
        }]
    };
    library.connection = Some(connection.clone());
    library.immich_connections = roster(&connection);
    library.snapshots[0].provider = Provider::Immich;
    library.snapshots[0].scope = "https://photos.example/api#user".into();
    library.snapshots[0].assets[0].key.provider = Provider::Immich;
    library.snapshots[0].assets[0].key.scope = "https://photos.example/api#user".into();
    let asset = library.snapshots[0].assets[0].clone();
    seed(root.path(), &library)?;
    assert!(
        store
            .validate_embedding_input(&asset, &asset, None)
            .is_err()
    );
    store.validate_embedding_input(&asset, &asset, Some(&connection))?;
    let mut replacement = connection.clone();
    replacement.credential_id = "new-account".into();
    library.connection = Some(replacement.clone());
    library.immich_connections = roster(&replacement);
    seed(root.path(), &library)?;
    assert!(
        store
            .validate_embedding_input(&asset, &asset, Some(&connection))
            .is_err()
    );
    replacement.address = "https://other.example/api".into();
    library.connection = Some(replacement.clone());
    library.immich_connections = roster(&replacement);
    seed(root.path(), &library)?;
    assert!(
        store
            .validate_embedding_input(&asset, &asset, Some(&replacement))
            .is_err()
    );
    Ok(())
}

#[test]
fn inference_restoration_requires_the_complete_current_provider_identity() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let first = store.configure_inference(256, 1536 << 20)?;
    let second = store.configure_inference(512, 1536 << 20)?;
    let original = suwop_core::inference::specification(256)?.model;
    for field in 0..5 {
        let mut incompatible = original.clone();
        match field {
            0 => incompatible.name.push_str("-other"),
            1 => incompatible.version.push_str("-old"),
            2 => incompatible.preprocessing.push_str("-other"),
            3 => incompatible.rendition.push_str("-original"),
            _ => incompatible.dimensions = 768,
        }
        store.register(&incompatible, &AnalysisBudget::default())?;
    }
    assert_eq!(store.status()?.len(), 7);
    drop(store);
    let reopened = Store::open(root.path())?;
    let statuses = reopened.compatible_inference_statuses()?;
    assert_eq!(statuses.len(), 2);
    assert!(statuses.iter().any(|s| s.model_key == first.model_key));
    assert!(statuses.iter().any(|s| s.model_key == second.model_key));
    Ok(())
}

#[test]
fn unavailable_immich_snapshot_revokes_analysis_until_freshly_available() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = state(1);
    library.snapshots[0].provider = Provider::Immich;
    library.snapshots[0].assets[0].key.provider = Provider::Immich;
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let job = store.pending(&key, 1)?.remove(0);
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 1)?.len(), 1);
    library.snapshots[0].access = ScanAccess::Unavailable;
    seed(root.path(), &library)?;
    assert!(store.pending(&key, 1)?.is_empty());
    assert!(
        store
            .submit(
                &key,
                &[EmbeddingInput {
                    job_id: job.id,
                    vector: vec![1.0; 4]
                }]
            )
            .is_err()
    );
    assert!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 1)?.is_empty());
    assert!(
        store
            .validate_embedding_input(&job.asset, &job.asset, None)
            .is_err()
    );
    library.snapshots[0].access = ScanAccess::Full;
    seed(root.path(), &library)?;
    assert_eq!(store.pending(&key, 1)?.len(), 1);
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 1)?.len(), 1);
    Ok(())
}

#[test]
fn selected_inference_survives_reopen_without_generation_guessing_or_resuming() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let first = store.configure_inference(256, 1536 << 20)?;
    store.configure_inference(512, 1536 << 20)?;
    store.configure_inference(256, 1536 << 20)?;
    store.pause_inference(&first.model_key, None)?;
    drop(store);
    let store = Store::open(root.path())?;
    let selected = store.selected_inference()?.ok_or("missing selection")?;
    assert_eq!(selected.model.dimensions, 256);
    assert_eq!(selected.inference.ok_or("missing journal")?.state, "paused");
    store.select_inference(512)?;
    let selected = store.select_inference(256)?;
    assert_eq!(selected.inference.ok_or("missing journal")?.state, "paused");
    drop(store);
    // No selected model must leave both journals unchanged.
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    db.execute_batch("DELETE FROM inference_selection;")?;
    drop(db);
    let store = Store::open(root.path())?;
    assert!(store.selected_inference()?.is_none());
    assert_eq!(
        store
            .inference_status(&first.model_key)?
            .ok_or("missing journal")?
            .state,
        "paused"
    );
    Ok(())
}

#[test]
fn selecting_unconfigured_model_does_not_enqueue_or_resume_work() -> Result {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path())?;
    let selected = store.select_inference(512)?;
    assert_eq!(selected.model.dimensions, 512);
    assert!(selected.analysis.is_none());
    assert!(selected.inference.is_none());
    assert!(store.status()?.is_empty());
    drop(store);
    let store = Store::open(root.path())?;
    assert_eq!(
        store
            .selected_inference()?
            .ok_or("missing selection")?
            .model
            .dimensions,
        512
    );
    assert!(store.select_inference(768).is_err());
    assert_eq!(
        store
            .selected_inference()?
            .ok_or("missing selection")?
            .model
            .dimensions,
        512
    );
    Ok(())
}

#[test]
fn failed_photo_recovery_survives_restart_and_preserves_originals() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(2))?;
    let key = store.configure_inference(256, 1536 << 20)?.model_key;
    let failed = store.pending(&key, 1)?[0].id.clone();
    assert!(store.fail_inference_job(&key, &failed, "Cannot decode")?);
    drop(store);
    let mut store = Store::open(root.path())?;
    let paused = store.inference_status(&key)?.ok_or("missing inference")?;
    assert_eq!(paused.state, "paused");
    assert_eq!(paused.failed_job.as_deref(), Some(failed.as_str()));
    let resumed = store.skip_failed_inference(&key, &failed, 1536 << 20)?;
    assert_eq!(resumed.state, "running");
    assert!(resumed.failed_job.is_none());
    let pending = store.pending(&key, 32)?;
    assert_eq!(pending.len(), 1);
    assert_ne!(pending[0].id, failed);
    store.submit(
        &key,
        &[EmbeddingInput {
            job_id: pending[0].id.clone(),
            vector: vec![1.0; 256],
        }],
    )?;
    while store.step()? {}
    let status = &store.status()?[0];
    assert_eq!(status.state, "ready");
    assert_eq!(status.indexed, 1);
    assert_eq!(status.skipped, 1);
    assert!(status.active_generation.is_some());
    assert_eq!(asset_count(root.path())?, 2);
    store.rebuild(&key, &AnalysisBudget::default())?;
    assert_eq!(store.pending(&key, 32)?.len(), 2);
    Ok(())
}

#[test]
fn failed_photo_actions_reject_other_models_and_stale_revisions() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(1))?;
    let first = store.configure_inference(256, 1536 << 20)?.model_key;
    let second = store.configure_inference(512, 1536 << 20)?.model_key;
    let job = store.pending(&first, 1)?[0].id.clone();
    assert!(!store.fail_inference_job(&second, &job, "Wrong model")?);
    assert!(
        store
            .skip_failed_inference(&first, &job, 1536 << 20)
            .is_err()
    );
    assert!(store.fail_inference_job(&first, &job, "Cannot decode")?);
    assert!(store.skip_failed_inference(&first, &job, 1).is_err());
    let mut revised = state(1);
    revised.snapshots[0].assets[0].revision = "2".into();
    seed(root.path(), &revised)?;
    assert!(
        store
            .inference_status(&first)?
            .ok_or("missing")?
            .failed_job
            .is_none()
    );
    assert!(
        store
            .skip_failed_inference(&first, &job, 1536 << 20)
            .is_err()
    );
    store.configure_inference(256, 1536 << 20)?;
    assert!(!store.fail_inference_job(&first, &job, "Obsolete failure")?);
    assert_eq!(
        store.inference_status(&first)?.ok_or("missing")?.state,
        "running"
    );
    assert_eq!(
        store.inference_status(&second)?.ok_or("missing")?.state,
        "running"
    );
    assert_eq!(store.pending(&first, 32)?.len(), 1);
    assert_eq!(store.status()?.iter().map(|s| s.skipped).sum::<u64>(), 0);
    Ok(())
}

#[test]
fn immich_lock_intent_revokes_analysis_jobs_and_published_hits() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut catalog = state(1);
    catalog.snapshots[0].provider = Provider::Immich;
    catalog.snapshots[0].assets[0].key.provider = Provider::Immich;
    catalog.snapshots[0].assets[0].key.asset_id = "cccccccc-0000-4000-8000-000000000000".into();
    seed(root.path(), &catalog)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.len(), 1);
    let asset = catalog.snapshots[0].assets[0].clone();
    catalog
        .immich_visibility_operations
        .push(serde_json::from_value(serde_json::json!({
            "id":"dddddddd-0000-4000-8000-000000000000", "scope":"test", "key":asset.key, "witnessDigest":"a".repeat(64),
            "from":"timeline", "to":"locked", "outcome":"unknown"
        }))?);
    seed(root.path(), &catalog)?;
    assert!(store.pending(&key, 32)?.is_empty());
    assert!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.is_empty());
    assert!(
        store
            .validate_embedding_input(&asset, &asset, None)
            .is_err()
    );
    Ok(())
}

#[test]
fn returning_assets_reclaim_detached_active_shards_one_at_a_time() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let library = state(65);
    seed(root.path(), &library)?;
    let budget = AnalysisBudget {
        max_batch_rows: 32,
        ..AnalysisBudget::default()
    };
    let key = store.register(&model(), &budget)?;
    supply(&mut store, &key)?;
    while store.step()? {}
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let count = || db.query_row("SELECT count(*) FROM shards", [], |r| r.get::<_, i64>(0));
    let generation = store.status()?[0].active_generation;
    assert_eq!(count()?, 3);
    for _ in 0..3 {
        let mut absent = library.clone();
        absent.snapshots[0].access = ScanAccess::Unavailable;
        seed(root.path(), &absent)?;
        seed(root.path(), &library)?;
        let old = db
            .prepare("SELECT id,generation FROM shards ORDER BY id")?
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        assert_eq!(store.status()?[0].awaiting_embeddings, 65);
        // No new vectors are required for reclamation. Each idle checkpoint drops one table.
        for remaining in (0..3).rev() {
            assert!(store.step()?);
            assert_eq!(count()?, remaining);
        }
        for (id, generation) in old {
            assert!(
                !root
                    .path()
                    .join("analysis")
                    .join(format!("g{generation}_s{id}.lance"))
                    .exists()
            );
        }
        drop(store);
        store = Store::open(root.path())?;
        supply(&mut store, &key)?;
        while store.step()? {}
        assert_eq!(store.status()?[0].active_generation, generation);
        assert_eq!(count()?, 3);
        assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 100)?.len(), 65);
    }
    Ok(())
}

#[test]
fn detached_cleanup_preserves_shared_shards_and_reclaims_detached_vectors() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let library = state(2);
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let mut partial = library.clone();
    partial.snapshots[0].assets.remove(0);
    seed(root.path(), &partial)?;
    seed(root.path(), &library)?;
    while store.step()? {}
    assert_eq!(store.prune()?, 0);
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.len(), 1);
    let mut absent = library.clone();
    absent.snapshots[0].access = ScanAccess::Unavailable;
    seed(root.path(), &absent)?;
    seed(root.path(), &library)?;
    drop(store);
    let mut store = Store::open(root.path())?;
    assert_eq!(store.prune()?, 1);
    assert_eq!(store.prune()?, 0);
    // The detached shard's vectors leave with its journal entry.
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM index_vectors v WHERE NOT EXISTS (SELECT 1 FROM shards s WHERE s.id=v.shard)",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.len(), 2);
    Ok(())
}

#[test]
fn confirmed_removal_detaches_shards_after_unavailable_and_limited_scans() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let library = state(2);
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}
    for access in [ScanAccess::Unavailable, ScanAccess::Limited] {
        let mut uncertain = library.clone();
        uncertain.snapshots[0].access = access;
        uncertain.snapshots[0].assets.clear();
        seed(root.path(), &uncertain)?;
        assert_eq!(store.prune()?, 0);
        drop(store);
        store = Store::open(root.path())?;
    }
    let mut missing = library.clone();
    missing.snapshots[0].assets.clear();
    let mut unstamped = missing.clone();
    unstamped.snapshots[0].scanned_at = None;
    seed(root.path(), &unstamped)?;
    assert_eq!(store.prune()?, 0);
    let mut other = missing.clone();
    other.snapshots[0].scope = "different-source".into();
    seed(root.path(), &other)?;
    assert_eq!(store.prune()?, 0);
    seed(root.path(), &missing)?;
    assert!(store.step()?);
    assert_eq!(store.prune()?, 0);
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    assert_eq!(
        db.query_row("SELECT count(*) FROM shards", [], |r| r.get::<_, i64>(0))?,
        0
    );
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM jobs WHERE shard IS NOT NULL",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        0
    );
    assert!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.is_empty());
    Ok(())
}

fn kept(root: &Path, table: &str) -> rusqlite::Result<i64> {
    let db = rusqlite::Connection::open(root.join("catalog.sqlite3"))?;
    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
}

#[test]
fn a_changed_photo_leaves_one_vector_in_a_shared_shard() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = state(2);
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}

    library.snapshots[0].assets[0].revision = "changed".into();
    seed(root.path(), &library)?;
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(kept(root.path(), "index_vectors")?, 2);
    assert_eq!(kept(root.path(), "jobs")?, 2);
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.len(), 2);
    Ok(())
}

#[test]
fn a_forgotten_connection_takes_its_analysis_with_it() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = state(3);
    let snapshot = &mut library.snapshots[0];
    snapshot.provider = Provider::Immich;
    for asset in &mut snapshot.assets {
        asset.key.provider = Provider::Immich;
    }
    let scope = snapshot.scope.clone();
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(kept(root.path(), "index_vectors")?, 3);

    suwop_catalog::Catalog::open(root.path())?
        .write(|tx| tx.forget_inventory(Provider::Immich, &scope))?;
    while store.step()? {}
    for table in ["index_vectors", "shards", "jobs"] {
        assert_eq!(kept(root.path(), table)?, 0, "{table}");
    }
    Ok(())
}

#[test]
fn hidden_photos_leave_the_search_and_keep_their_vectors() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let library = state(2);
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}
    let found = store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?;
    assert_eq!(found.len(), 2);
    for hit in found {
        let source = library.snapshots[0]
            .assets
            .iter()
            .find(|asset| asset.key == hit.asset)
            .ok_or("the search names a photo of the library")?;
        assert_eq!(hit.revision, source.revision);
    }

    let mut hidden = library.clone();
    for asset in &mut hidden.snapshots[0].assets {
        asset.apple_visibility = AppleVisibility::Hidden;
    }
    seed(root.path(), &hidden)?;
    assert!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.is_empty());
    assert!(store.pending(&key, 32)?.is_empty());
    assert_eq!(store.prune()?, 0);
    Ok(())
}

#[test]
fn explicit_exclusions_survive_visibility_refresh_until_revision_or_rebuild() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    seed(root.path(), &state(1))?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let job = store.pending(&key, 1)?.remove(0);
    store.skip(&key, &job.id, "unsupported media")?;
    for access in [ScanAccess::Unavailable, ScanAccess::Limited] {
        let mut hidden = state(0);
        hidden.snapshots[0].access = access;
        seed(root.path(), &hidden)?;
        drop(store);
        store = Store::open(root.path())?;
        seed(root.path(), &state(1))?;
        assert!(store.pending(&key, 1)?.is_empty());
        assert_eq!(store.status()?[0].skipped, 1);
    }
    let db = rusqlite::Connection::open(root.path().join("catalog.sqlite3"))?;
    let reason: String = db.query_row("SELECT reason FROM jobs WHERE id=?1", [&job.id], |r| {
        r.get(0)
    })?;
    assert_eq!(reason, "unsupported media");
    let mut changed = state(1);
    changed.snapshots[0].assets[0].revision = "2".into();
    seed(root.path(), &changed)?;
    assert_eq!(store.pending(&key, 1)?[0].asset.revision, "2");
    store.rebuild(&key, &AnalysisBudget::default())?;
    assert_eq!(store.pending(&key, 1)?.len(), 1);
    assert_eq!(store.status()?[0].skipped, 0);
    Ok(())
}

fn live_wire_library(
    index: usize,
) -> std::result::Result<CatalogFixture, Box<dyn std::error::Error>> {
    let corpus: serde_json::Value = serde_json::from_str(include_str!(
        "../../suwop-core/tests/fixtures/live-journal-wire.json"
    ))?;
    Ok(serde_json::from_value(
        corpus["validStates"][index]["library"].clone(),
    )?)
}
#[test]
fn live_held_immich_original_never_enters_analysis() -> Result {
    let held = live_wire_library(0)?.immich_live_operations[0]
        .intent
        .resources[0]
        .initial
        .key
        .clone();
    let analysed = |journal: bool| -> std::result::Result<Vec<String>, Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let mut store = Store::open(root.path())?;
        let mut library = state(2);
        let mut immich = library.snapshots[0].clone();
        immich.provider = Provider::Immich;
        immich.scope = held.scope.clone();
        immich.assets[0].key = held.clone();
        immich.assets[1].key = AssetKey {
            provider: Provider::Immich,
            scope: held.scope.clone(),
            asset_id: "0000ffff-0000-4000-8000-000000000000".into(),
        };
        library.snapshots.push(immich);
        if journal {
            library.immich_live_operations = live_wire_library(0)?.immich_live_operations;
        }
        seed(root.path(), &library)?;
        let key = store.register(&model(), &AnalysisBudget::default())?;
        Ok(store
            .pending(&key, 32)?
            .into_iter()
            .map(|job| job.asset.key.asset_id)
            .collect())
    };
    let with_journal = analysed(true)?;
    assert!(!with_journal.contains(&held.asset_id));
    assert!(with_journal.contains(&"0000ffff-0000-4000-8000-000000000000".to_string()));
    // Control: the same original is analysed once no Live record holds it.
    assert!(analysed(false)?.contains(&held.asset_id));
    Ok(())
}

fn immich_photo() -> CatalogFixture {
    let mut library = state(1);
    let snapshot = &mut library.snapshots[0];
    snapshot.provider = Provider::Immich;
    snapshot.assets[0].key.provider = Provider::Immich;
    library
}

#[test]
fn a_connection_that_returned_takes_its_analysis_with_it() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let mut library = immich_photo();
    library.snapshots.push(state(0).snapshots.remove(0));
    let scope = &library.snapshots[0].scope;
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    supply(&mut store, &key)?;
    while store.step()? {}
    let catalog = suwop_catalog::Catalog::open(root.path())?;
    catalog.write(|tx| tx.forget_inventory(Provider::Immich, scope))?;
    seed(root.path(), &library)?;
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.search(&key, &[1.0, 0.1, 0.2, 0.3], 10)?.len(), 1);
    catalog.write(|tx| tx.forget_inventory(Provider::Immich, scope))?;
    while store.step()? {}
    assert_eq!(kept(root.path(), "index_vectors")?, 0);
    Ok(())
}

#[test]
fn a_photo_that_returns_before_its_vector_is_indexed_is_analyzed_again() -> Result {
    let root = tempfile::tempdir()?;
    let mut store = Store::open(root.path())?;
    let library = state(2);
    seed(root.path(), &library)?;
    let key = store.register(&model(), &AnalysisBudget::default())?;
    let job = store.pending(&key, 1)?.remove(0);
    store.submit(
        &key,
        &[EmbeddingInput {
            job_id: job.id,
            vector: vec![1.0, 0.1, 0.2, 0.3],
        }],
    )?;
    while store.step()? {}
    assert_eq!(kept(root.path(), "embedding_vectors")?, 1);
    let mut limited = state(0);
    limited.snapshots[0].access = ScanAccess::Limited;
    seed(root.path(), &limited)?;
    seed(root.path(), &library)?;
    while store.step()? {}
    supply(&mut store, &key)?;
    while store.step()? {}
    assert_eq!(store.status()?[0].indexed, 2);
    Ok(())
}
