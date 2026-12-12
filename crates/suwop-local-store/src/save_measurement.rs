#[path = "../tests/fixtures/catalog.rs"]
mod fixture;

use crate::Store;
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use suwop_catalog::model::{PhotoResource, ResourceRole};
use suwop_core::analysis::AnalysisBudget;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const GROUPS: [&str; 9] = [
    "library_read",
    "library_write",
    "asset_diff",
    "enqueue",
    "asset_keys_insert",
    "mark_obsolete",
    "other_cleanup",
    "transaction",
    "catalog_rows",
];
const SCENARIOS: &[&str] = &["unchanged", "one-change", "one-growth", "fingerprint-batch"];

thread_local! {
    static PROFILE: RefCell<[Duration; GROUPS.len()]> =
        const { RefCell::new([Duration::ZERO; GROUPS.len()]) };
}

fn profile(event: TraceEvent<'_>) {
    if let TraceEvent::Profile(statement, elapsed) = event {
        let sql = statement.sql();
        let group = if sql.starts_with("SELECT json FROM library_state")
            || sql.starts_with("SELECT journal,revision FROM library_state")
        {
            0
        } else if sql.starts_with("INSERT INTO library_state") {
            1
        } else if sql.starts_with("SELECT id FROM assets")
            || sql.starts_with("DELETE FROM assets")
            || sql.starts_with("INSERT INTO assets")
        {
            2
        } else if sql.starts_with("INSERT OR IGNORE INTO jobs")
            || sql.starts_with("UPDATE jobs SET state='awaiting'")
            || sql.starts_with("UPDATE generations")
        {
            3
        } else if sql.starts_with("INSERT OR IGNORE INTO analysis_asset_keys") {
            4
        } else if sql.starts_with("UPDATE jobs SET state='obsolete'") {
            5
        } else if sql.starts_with("BEGIN") || sql == "COMMIT" {
            7
        } else if sql.contains("catalog_rows") || sql.contains("snapshot_assets") {
            8
        } else {
            6
        };
        PROFILE.with_borrow_mut(|times| times[group] += elapsed);
    }
}

#[allow(clippy::print_stdout)]
fn measure_fields(state: &suwop_core::app::CatalogFixture) -> Result {
    let fields = serde_json::to_value(state)?;
    let fields = fields.as_object().ok_or("Expected library fields")?;
    for (name, value) in fields {
        println!("field,{name},{}", serde_json::to_vec(value)?.len());
    }
    Ok(())
}

fn change_fixture(state: &mut suwop_core::app::CatalogFixture, scenario: &str) {
    match scenario {
        "one-change" => state.snapshots[0].assets[0].revision = "2".into(),
        "one-growth" => state.snapshots[0].assets[0].revision = "2-longer-revision".into(),
        "fingerprint-batch" => {
            for asset in state.snapshots[0].assets.iter_mut().take(20) {
                asset.resources[0].sha1 = Some("a".repeat(40));
                asset.resources[0].bytes = Some(123_456);
                asset.inventory_complete = true;
            }
        }
        _ => {}
    }
}

#[test]
#[ignore = "benchmark; run with cargo test --release -p suwop-local-store --lib measure_resave -- --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn measure_resave() -> Result {
    let assets = std::env::var("SUWOP_MEASURE_ASSETS").ok();
    let count = assets.as_deref().map(str::parse).transpose()?;
    let counts = if count.is_some() {
        count.as_slice()
    } else {
        &[10_000, 100_000]
    };
    let scenario = std::env::var("SUWOP_MEASURE_SCENARIO").ok();
    let scenarios: &[&str] = match scenario.as_deref() {
        Some("seed") => &["seed"],
        Some(scenario) => SCENARIOS
            .iter()
            .position(|name| *name == scenario)
            .map(|index| &SCENARIOS[index..=index])
            .ok_or("Unknown measurement scenario")?,
        None => SCENARIOS,
    };
    print!("assets,scenario,journal_bytes,wal_bytes,rows_changed,save_ms");
    for name in GROUPS {
        print!(",{name}_sql_ms");
    }
    println!();
    for count in counts {
        for scenario in scenarios {
            let root = tempfile::tempdir()?;
            let mut store = Store::open(root.path())?;
            let mut state = fixture::state(*count);
            if *scenario == "fingerprint-batch" {
                assert!(*count >= 20);
                for asset in state.snapshots[0].assets.iter_mut().take(20) {
                    asset.resources.push(PhotoResource {
                        id: asset.key.asset_id.clone(),
                        name: asset.name.clone(),
                        role: ResourceRole::Image,
                        sha1: None,
                        bytes: None,
                    });
                }
            }
            store.register(&fixture::model(), &AnalysisBudget::default())?;
            store.persist(&state)?;
            if *count == 100_000 && matches!(*scenario, "unchanged" | "seed") {
                measure_fields(&state)?;
            }
            if *scenario == "seed" {
                continue;
            }
            change_fixture(&mut state, scenario);
            store.db.execute_batch("PRAGMA wal_autocheckpoint=0;")?;
            let (busy, frames, _): (i64, i64, i64) =
                store
                    .db
                    .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })?;
            assert_eq!((busy, frames), (0, 0));
            let wal = root.path().join("catalog.sqlite3-wal");
            assert_eq!(wal.metadata()?.len(), 0);

            let before = store.db.total_changes();
            PROFILE.with_borrow_mut(|times| *times = [Duration::ZERO; GROUPS.len()]);
            store
                .db
                .trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(profile));
            let start = Instant::now();
            let result = store.persist(&state);
            let elapsed = start.elapsed();
            store.db.trace_v2(TraceEventCodes::empty(), None);
            result?;
            let rows = store.db.total_changes() - before;
            let wal_bytes = wal.metadata()?.len();
            let journal_bytes: i64 = store.db.query_row(
                if store
                    .db
                    .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?
                    < 6
                {
                    "SELECT length(CAST(json AS BLOB)) FROM library_state"
                } else {
                    "SELECT length(CAST(journal AS BLOB)) FROM library_state"
                },
                [],
                |row| row.get(0),
            )?;
            print!(
                "{count},{scenario},{journal_bytes},{wal_bytes},{rows},{:.3}",
                elapsed.as_secs_f64() * 1000.0
            );
            PROFILE.with_borrow(|times| {
                for time in times {
                    print!(",{:.3}", time.as_secs_f64() * 1000.0);
                }
            });
            println!();
        }
    }
    Ok(())
}
