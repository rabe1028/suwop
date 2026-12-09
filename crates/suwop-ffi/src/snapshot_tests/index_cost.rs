use super::model;
use crate::projection::{Projection, ProjectionApp, Query, Selection};
use crux_core::{App, Request};
use serde_json::{Value, json};
use std::{
    hint::black_box,
    mem::size_of_val,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use suwop_core::{
    app::{Effect, Event, Model, SavedLibrary, ShellOperation, ShellResponse},
    domain::{
        FileSignature, PhotoResource, ResourceRole, StoredAsset, TransferBundle, TransferFile,
    },
    immich_live_writes::CURRENT_SCHEMA_VERSION,
};
use suwop_local_store::Store;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn reply(request: &mut Request<ShellOperation>, value: Value) -> Result<()> {
    request.resolve(ShellResponse {
        value: Some(value),
        error: None,
    })?;
    Ok(())
}

fn owned_payload_bytes(state: &SavedLibrary) -> usize {
    let snapshot = &state.snapshots[0];
    state.apple_scope.len()
        + size_of_val(state.snapshots.as_slice())
        + snapshot.scope.len()
        + size_of_val(snapshot.assets.as_slice())
        + snapshot
            .assets
            .iter()
            .map(|asset| {
                let resource = &asset.resources[0];
                asset.key.scope.len()
                    + asset.key.asset_id.len()
                    + asset.name.len()
                    + asset.revision.len()
                    + size_of_val(asset.resources.as_slice())
                    + resource.id.len()
                    + resource.name.len()
                    + resource.sha1.as_ref().map_or(0, String::len)
            })
            .sum::<usize>()
}

fn export_value(asset: &StoredAsset, i: usize) -> Result<Value> {
    let mut asset = asset.clone();
    asset.resources[0].sha1 = Some(format!("{i:040x}"));
    Ok(serde_json::to_value(TransferBundle {
        files: vec![TransferFile {
            resource: asset.resources[0].clone(),
            path: "/tmp/synthetic-index/original".into(),
            signature: FileSignature {
                sha256: "a".repeat(64),
                bytes: 1_000_000,
            },
        }],
        assets: vec![asset],
    })?)
}

fn persist_effect(
    request: &Request<ShellOperation>,
    store: &mut Store,
    i: usize,
) -> Result<[Duration; 2]> {
    let ShellOperation::Persist(state) = &request.operation else {
        return Err("expected persist request".into());
    };
    assert!(state.snapshots[0].assets[i].fingerprints_complete());
    let start = Instant::now();
    drop(black_box(serde_json::to_vec(&request.operation)?));
    let encode = start.elapsed();
    let start = Instant::now();
    store.persist(state)?;
    Ok([encode, start.elapsed()])
}

fn views(
    app: &ProjectionApp,
    query: &Query,
    model: &Model,
    assets: usize,
) -> Result<[Duration; 2]> {
    let start = Instant::now();
    let library = black_box(app.view(model));
    let library_time = start.elapsed();
    assert!(matches!(library, Projection::Library(ref view) if view.photos.len() == assets));
    drop(library);

    *query.lock().map_err(|_| "query lock")? = Some(Selection::Compact);
    let start = Instant::now();
    let compact = black_box(app.view(model));
    let compact_time = start.elapsed();
    assert!(matches!(compact, Projection::Compact(ref view) if view.assets.len() == assets));
    *query.lock().map_err(|_| "query lock")? = None;
    Ok([library_time, compact_time])
}

fn fixture(assets: u32, indexed: usize) -> Model {
    let mut model = model(assets);
    model.state.schema_version = CURRENT_SCHEMA_VERSION;
    model.state.snapshots[0].scanned_at = Some(1.0);
    model.ready = true;
    for (i, asset) in model.state.snapshots[0].assets.iter_mut().enumerate() {
        asset.resources.push(PhotoResource {
            id: "original".into(),
            name: asset.name.clone(),
            role: ResourceRole::Image,
            sha1: (i < indexed).then(|| format!("{i:040x}")),
            bytes: Some(1_000_000),
        });
    }
    model
}

#[allow(clippy::print_stdout)]
fn print_medians(
    assets: usize,
    indexed: usize,
    bytes: usize,
    first_export: Duration,
    samples: &[[Duration; 8]],
) {
    print!(
        "{assets},{indexed},{bytes},{:.4}",
        first_export.as_secs_f64() * 1e3
    );
    for column in 0..samples[0].len() {
        let mut times: Vec<_> = samples.iter().map(|sample| sample[column]).collect();
        times.sort_unstable();
        print!(",{:.4}", times[times.len() / 2].as_secs_f64() * 1e3);
    }
    println!();
}

fn measure(assets: u32, indexed: u32, store: &mut Store) -> Result<()> {
    const SAMPLES: u32 = 5;
    const STRIDE: u32 = 20;
    let indexed = usize::try_from(indexed)?;
    let mut model = fixture(assets, indexed);
    let assets = usize::try_from(assets)?;
    let query = Arc::new(Mutex::new(None));
    let app = ProjectionApp::new(Arc::clone(&query));
    store.persist(&model.state)?;

    let mut command = app.update(Event::Index { id: "cost".into() }, &mut model);
    let Some(Effect::Io(mut workspace)) = command.effects().next() else {
        return Err("missing workspace request".into());
    };
    assert!(matches!(
        workspace.operation,
        ShellOperation::Workspace { .. }
    ));
    let start = Instant::now();
    reply(&mut workspace, json!("/tmp/synthetic-index"))?;
    let mut count = command
        .events()
        .next()
        .ok_or("missing initial count progress")?;
    let first_export = start.elapsed();

    let (mut count_time, mut between, mut samples, mut bytes) =
        (Duration::ZERO, Duration::ZERO, Vec::new(), 0);
    for n in 0..=STRIDE * SAMPLES {
        let i = indexed + usize::try_from(n)?;
        assert!(matches!(count, Event::FetchProgress { .. }));
        let start = Instant::now();
        let count_command = app.update(count, &mut model);
        count_time += start.elapsed();
        drop(black_box(count_command));

        let Some(Effect::Io(mut export)) = command.effects().next() else {
            return Err("missing export request".into());
        };
        let ShellOperation::AppleExport { keys, .. } = &export.operation else {
            return Err("expected Apple export".into());
        };
        let asset = &model.state.snapshots[0].assets[i];
        assert_eq!(keys.as_slice(), std::slice::from_ref(&asset.key));
        let value = export_value(asset, i)?;
        let start = Instant::now();
        reply(&mut export, value)?;
        if n % STRIDE != 0 {
            count = command
                .events()
                .next()
                .ok_or("missing count progress between saves")?;
            between += start.elapsed();
            continue;
        }
        let Some(Effect::Io(mut persist)) = command.effects().next() else {
            return Err("missing persist request".into());
        };
        let prepare = start.elapsed();
        let [encode, sqlite] = persist_effect(&persist, store, i)?;
        let start = Instant::now();
        reply(&mut persist, Value::Null)?;
        let progress = command.events().next().ok_or("missing full progress")?;
        let publish = start.elapsed();
        let Event::Progress {
            state,
            status,
            clear_count_progress: true,
            ..
        } = &progress
        else {
            return Err("expected checkpoint progress".into());
        };
        bytes = owned_payload_bytes(state) + status.len();

        let start = Instant::now();
        let checkpoint_command = app.update(progress, &mut model);
        let reducer_time = start.elapsed();
        drop(black_box(checkpoint_command));
        assert!(model.fetch_status.is_none());
        assert!(model.state.snapshots[0].assets[i].fingerprints_complete());
        let [library_time, compact_time] = views(&app, &query, &model, assets)?;
        count = command
            .events()
            .next()
            .ok_or("missing count progress after save")?;

        if n > 0 {
            samples.push([
                std::mem::take(&mut count_time) / STRIDE,
                std::mem::take(&mut between) / (STRIDE - 1),
                reducer_time,
                prepare + publish,
                encode,
                sqlite,
                library_time,
                compact_time,
            ]);
        } else {
            count_time = Duration::ZERO;
        }
    }

    print_medians(assets, indexed, bytes, first_export, &samples);
    Ok(())
}

#[test]
#[ignore = "release benchmark; run index_checkpoint_cost with --ignored --nocapture"]
#[allow(clippy::print_stdout)]
fn index_checkpoint_cost() -> Result<()> {
    assert!(!black_box(cfg!(debug_assertions)), "run with --release");
    println!(
        "assets,preindexed,heap_bytes_per_clone,first_export_ms,count_ms,between_saves_ms,reducer_ms,checkpoint_bookends_ms,persist_encode_ms,sqlite_ms,library_ms,compact_ms"
    );
    let filter = std::env::var("SUWOP_INDEX_COST_ASSETS")
        .ok()
        .map(|s| s.parse::<u32>())
        .transpose()?;
    let phase = std::env::var("SUWOP_INDEX_COST_PREINDEXED")
        .ok()
        .map(|s| s.parse::<u32>())
        .transpose()?;
    for (assets, indexed) in [
        (1_000, 500),
        (10_000, 0),
        (10_000, 5_000),
        (10_000, 9_800),
        (50_000, 25_000),
    ] {
        if filter.is_some_and(|value| value != assets)
            || phase.is_some_and(|value| value != indexed)
        {
            continue;
        }
        let path = std::env::temp_dir().join(format!(
            "suwop-index-cost-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        std::fs::create_dir(&path)?;
        let scratch = Scratch(path);
        measure(assets, indexed, &mut Store::open(&scratch.0)?)?;
    }
    Ok(())
}
