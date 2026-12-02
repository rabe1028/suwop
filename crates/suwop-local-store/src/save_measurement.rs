#[path = "../tests/fixtures/catalog.rs"]
mod fixture;

use crate::Store;
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use suwop_core::analysis::AnalysisBudget;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const GROUPS: [&str; 8] = [
    "library_read",
    "library_write",
    "asset_diff",
    "enqueue",
    "asset_keys_insert",
    "mark_obsolete",
    "other_cleanup",
    "transaction",
];

thread_local! {
    static PROFILE: RefCell<[Duration; GROUPS.len()]> =
        const { RefCell::new([Duration::ZERO; GROUPS.len()]) };
}

fn profile(event: TraceEvent<'_>) {
    if let TraceEvent::Profile(statement, elapsed) = event {
        let sql = statement.sql();
        let group = if sql.starts_with("SELECT json FROM library_state") {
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
        } else {
            6
        };
        PROFILE.with_borrow_mut(|times| times[group] += elapsed);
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
        Some("unchanged") => &["unchanged"],
        Some("one-change") => &["one-change"],
        None => &["unchanged", "one-change"],
        _ => return Err("Expected seed, unchanged, or one-change".into()),
    };
    print!("assets,scenario,json_bytes,wal_bytes,rows_changed,save_ms");
    for name in GROUPS {
        print!(",{name}_sql_ms");
    }
    println!();
    for count in counts {
        for scenario in scenarios {
            let root = tempfile::tempdir()?;
            let mut store = Store::open(root.path())?;
            let mut state = fixture::state(*count);
            store.register(&fixture::model(), &AnalysisBudget::default())?;
            store.persist(&state)?;
            if *scenario == "seed" {
                continue;
            }
            if *scenario == "one-change" {
                state.snapshots[0].assets[0].revision = "2".into();
            }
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
            let json_bytes: i64 = store.db.query_row(
                "SELECT length(CAST(json AS BLOB)) FROM library_state",
                [],
                |row| row.get(0),
            )?;
            print!(
                "{count},{scenario},{json_bytes},{wal_bytes},{rows},{:.3}",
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
