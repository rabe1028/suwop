use crux_core::Core;
use suwop_catalog::fixture::{trace_asset_rows, with_temp_root};
use suwop_core::{
    app::{Effect, Event, Model, ShellOperation, ShellResponse, Suwop},
    domain::{
        FileSignature, LibrarySnapshot, Provider, ScanAccess, StoredAsset, TransferBundle,
        TransferFile,
    },
};

use serde_json::{Value, json};
use std::time::Instant;
use suwop_catalog::{Catalog, ScanEnd, Upsert};
use suwop_core::synthetic;

#[cfg(target_vendor = "apple")]
fn footprint() -> Result<u64, String> {
    unsafe extern "C" {
        static mach_task_self_: u32;
        fn task_info(task: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    }
    const TASK_VM_INFO: i32 = 22;
    const REV1_WORDS: u32 = 38;
    let mut info = [0u64; 19];
    let mut count = REV1_WORDS;
    // SAFETY: Darwin task_vm_info rev1 is 38 natural_t words ending in phys_footprint.
    let result = unsafe {
        task_info(
            mach_task_self_,
            TASK_VM_INFO,
            info.as_mut_ptr().cast(),
            &raw mut count,
        )
    };
    if result != 0 || count != REV1_WORDS {
        return Err("FOOTPRINT_UNAVAILABLE".into());
    }
    Ok(info[18])
}
#[cfg(not(target_vendor = "apple"))]
fn footprint() -> Result<u64, String> {
    Err("FOOTPRINT_UNAVAILABLE".into())
}

pub fn run(input: &str) -> Result<Value, String> {
    let (core_only, input) = input
        .strip_prefix("core:")
        .map_or((false, input), |size| (true, size));
    let n = match input {
        "10000" => 10_000,
        "25000" => 25_000,
        "50000" => 50_000,
        "100000" => 100_000,
        _ => return Err("INVALID_BENCH_SIZE".into()),
    };
    if core_only {
        return core_bench(n).map_err(|_| "CORE_BENCH_FAILED".into());
    }
    bench(n).map_err(|_| "CATALOG_BENCH_FAILED".into())
}
fn bench(n: usize) -> Result<Value, Box<dyn std::error::Error>> {
    let generation = Instant::now();
    let mut library = synthetic::generate(246, n);
    for snapshot in &mut library.snapshots {
        for (i, a) in snapshot.assets.iter_mut().enumerate() {
            a.latitude = Some(35. + f64::from(u32::try_from(i % 1000)?) / 100.);
            a.longitude = Some(139.);
        }
    }
    let generation = generation.elapsed().as_secs_f64();
    let baseline = footprint()?;
    let (stop, sampler) = std::sync::mpsc::channel::<()>();
    let monitor = std::thread::spawn(move || -> Result<u64, String> {
        let mut peak = baseline;
        loop {
            peak = peak.max(footprint()?);
            if !matches!(
                sampler.recv_timeout(std::time::Duration::from_millis(1)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ) {
                return Ok(peak);
            }
        }
    });
    let start = Instant::now();
    let c = Catalog::open_temp()?;
    let scopes = scan_listing(&c, &library, false)?;
    for batch in library.receipts.chunks(128) {
        c.write(|tx| {
            for r in batch {
                tx.fixture_receipt(r)?;
            }
            Ok(())
        })?;
    }
    let ingest = start.elapsed().as_secs_f64();
    let start = Instant::now();
    scan_listing(&c, &library, true)?;
    let reingest = start.elapsed().as_secs_f64();
    let mut times = Vec::with_capacity(1000);
    let mut random = 246u64;
    for i in 0..2000 {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let mut index = usize::try_from(random >> 32)? % n;
        let (scope, a) = library
            .snapshots
            .iter_mut()
            .zip(&scopes)
            .find_map(|(s, id)| {
                if index < s.assets.len() {
                    Some((*id, &mut s.assets[index]))
                } else {
                    index -= s.assets.len();
                    None
                }
            })
            .ok_or("invalid index")?;
        let mode = if i % 2 == 0 {
            a.is_favorite = !a.is_favorite;
            Upsert::Verified
        } else {
            a.resources[0].sha1 = Some(format!("{random:040x}"));
            Upsert::Fingerprints
        };
        let t = Instant::now();
        c.write(|tx| tx.upsert_assets(scope, std::slice::from_ref(a), mode))?;
        let elapsed = t.elapsed().as_secs_f64() * 1000.;
        if mode == Upsert::Verified {
            times.push(elapsed);
        }
    }
    drop(stop);
    let peak = monitor.join().map_err(|_| "FOOTPRINT_UNAVAILABLE")??;
    let (stage, recovery) = stage_metrics(&c, &library)?;
    let mut result = crate::query::metrics(&c, &library.snapshots[0].assets)?;
    drop(library);
    times.sort_by(f64::total_cmp);
    let (integrity, rebuild) = c.read(|tx| Ok((tx.integrity_check()?, tx.matches_rebuild()?)))?;
    let base = json!({"assets":n,"stage_p95_ms":stage,"recover_open_ms":recovery,"generation_s":generation,"ingest_s":ingest,"reingest_s":reingest,"peak_delta_bytes":peak-baseline,"favorite_p50_ms":times[499],"favorite_p95_ms":times[949],"largest_closure":c.largest_closure(),"integrity":integrity,"rebuild":rebuild});
    result
        .as_object_mut()
        .ok_or("Invalid report")?
        .extend(base.as_object().ok_or("Invalid report")?.clone());
    Ok(result)
}

fn stage_metrics(
    c: &Catalog,
    library: &suwop_core::app::CatalogFixture,
) -> Result<(f64, f64), Box<dyn std::error::Error>> {
    use suwop_core::metadata::MetadataRecord;
    c.recover_open()?;
    let mut samples = vec![];
    for (i, asset) in library.snapshots[0].assets.iter().take(50).enumerate() {
        let mut record = library.metadata_operations[0].clone();
        record.id = format!("abcdef01-0000-4000-8000-{i:012x}");
        record.keys[0] = asset.key.clone();
        record.before[0].asset = asset.clone();
        let start = Instant::now();
        let stage = c.persist_stage(&record, None)?;
        samples.push(start.elapsed().as_secs_f64() * 1000.);
        stage.authorize(&record)?;
    }
    if c.read(|tx| Ok(tx.journal_in_flight::<MetadataRecord>()?.len()))? != 50 {
        return Err("invalid active count".into());
    }
    let start = Instant::now();
    c.recover_open()?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    if c.read(|tx| Ok(tx.journal_in_flight::<MetadataRecord>()?.len()))? != 0 {
        return Err("recovery failed".into());
    }
    samples.sort_by(f64::total_cmp);
    Ok((samples[47], elapsed))
}

fn scan_listing(
    c: &Catalog,
    library: &suwop_core::app::CatalogFixture,
    unchanged: bool,
) -> Result<Vec<suwop_catalog::ScopeId>, Box<dyn std::error::Error>> {
    let mut scopes = vec![];
    for s in &library.snapshots {
        let (scope, scan) = c
            .write(|tx| {
                let scope = tx.scope(s.provider, &s.scope)?;
                Ok((scope, tx.begin_scan(scope)?))
            })?
            .value;
        scopes.push(scope);
        for batch in s.assets.chunks(512) {
            let report = c.write(|tx| tx.scan_batch(scan, batch, &[]))?.value;
            if unchanged && report.changed != 0 {
                return Err("UNEXPECTED_REINGEST_CHANGE".into());
            }
        }
        let end = ScanEnd::Full {
            access: s.access,
            scanned_at: s.scanned_at.ok_or("missing date")?,
            token: None,
        };
        loop {
            let report = c.write(|tx| tx.finish_scan(scan, &end))?.value;
            if unchanged && report.removed != 0 {
                return Err("UNEXPECTED_REINGEST_REMOVAL".into());
            }
            if report.finished {
                break;
            }
        }
    }
    Ok(scopes)
}

type BenchResult<T> = Result<T, Box<dyn std::error::Error>>;

#[cfg(target_vendor = "apple")]
fn cpu() -> BenchResult<std::time::Duration> {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    // SAFETY: Darwin CLOCK_PROCESS_CPUTIME_ID is 12 and takes no pointers.
    let ns = unsafe { clock_gettime_nsec_np(12) };
    if ns == 0 {
        return Err("CPU_CLOCK_UNAVAILABLE".into());
    }
    Ok(std::time::Duration::from_nanos(ns))
}
#[cfg(not(target_vendor = "apple"))]
fn cpu() -> BenchResult<std::time::Duration> {
    Err("CPU_CLOCK_UNAVAILABLE".into())
}

fn elapsed_cpu_ms(start: std::time::Duration) -> BenchResult<f64> {
    Ok(cpu()?
        .checked_sub(start)
        .ok_or("invalid CPU clock")?
        .as_secs_f64()
        * 1000.)
}

fn core_bench(n: usize) -> BenchResult<Value> {
    with_temp_root(|root| {
        let seed = Catalog::open(root)?;
        let mut snapshot = LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            access: ScanAccess::Full,
            scanned_at: Some(1_780_000_000.),
            assets: vec![],
        };
        for first in (0..n).step_by(512) {
            snapshot.assets = synthetic::gallery_batch(first, 512.min(n - first));
            if first == 0 {
                for a in snapshot.assets.iter_mut().take(128) {
                    a.resources[0].sha1 = None;
                }
            }
            seed.write(|tx| tx.fixture_snapshot(&snapshot))?;
        }
        seed.flush_fixture()?;
        drop(seed);
        snapshot.assets.clear();
        let start = Instant::now();
        let (opened, rows) = trace_asset_rows(|| -> BenchResult<_> {
            let catalog = Catalog::open(root)?;
            let model = Model::with_catalog(catalog.clone());
            let access = model.access.clone();
            let core = Core::new_with(Suwop, model);
            let effects = core.process_event(Event::Initialize {
                scope: snapshot.scope.clone(),
            });
            if !effects.is_empty() || core.view().error.is_some() {
                return Err("core start failed".into());
            }
            Ok((catalog, core, access))
        });
        let start_ms = start.elapsed().as_secs_f64() * 1000.;
        let (catalog, core, access) = opened?;
        access.grant(&snapshot);
        catalog.write(|tx| {
            tx.set_apple_gate(true)?;
            let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
            tx.set_full_access(scope, true)
        })?;
        let mut native = synthetic::gallery_batch(0, 22);
        let favorite = native.pop().ok_or("missing favorite")?;
        let favorite_ms = toggle(&core, &catalog, &favorite)?;
        let (setup_ms, checkpoint_ms) = checkpoint(&core, &catalog, native)?;
        Ok(
            json!({"assets":n,"core_start_ms":start_ms,"core_start_asset_rows":rows,
            "core_favorite_cpu_ms":favorite_ms,"index_setup_cpu_ms":setup_ms,
            "index_checkpoint_cpu_ms":checkpoint_ms}),
        )
    })
}

fn reply(core: &Core<Suwop>, effects: Vec<Effect>, value: Value) -> BenchResult<Vec<Effect>> {
    let [Effect::Io(mut request)] = effects
        .try_into()
        .map_err(|_: Vec<Effect>| "expected one effect")?;
    Ok(core.resolve(
        &mut request,
        ShellResponse {
            value: Some(value),
            error: None,
        },
    )?)
}

fn toggle(core: &Core<Suwop>, catalog: &Catalog, native: &StoredAsset) -> BenchResult<f64> {
    let mut asset = catalog
        .read(|tx| tx.asset(&native.key))?
        .ok_or("missing favorite")?;
    let event = Event::SetFavorite {
        keys: vec![asset.key.clone()],
        value: !asset.is_favorite,
        expected_apple: vec![(&asset).into()],
    };
    let start = cpu()?;
    let effects = core.process_event(event);
    let [Effect::Io(request)] = effects.as_slice() else {
        return Err("missing favorite effect".into());
    };
    let ShellOperation::AppleFavorite { value, .. } = request.operation else {
        return Err("unexpected favorite effect".into());
    };
    asset.is_favorite = value;
    asset.revision.push_str("-favorite");
    let next = reply(core, effects, json!([asset]))?;
    let elapsed = elapsed_cpu_ms(start)?;
    let view = core.view();
    if !next.is_empty()
        || view.busy
        || view.error.is_some()
        || value == native.is_favorite
        || catalog
            .read(|tx| tx.asset(&asset.key))?
            .is_none_or(|a| a.is_favorite != value)
    {
        return Err("favorite not committed".into());
    }
    Ok(elapsed)
}

fn checkpoint(
    core: &Core<Suwop>,
    catalog: &Catalog,
    mut native: Vec<StoredAsset>,
) -> BenchResult<(f64, f64)> {
    let start = cpu()?;
    let effects = core.process_event(Event::Index { id: "index".into() });
    if !matches!(effects.as_slice(), [Effect::Io(r)] if matches!(r.operation, ShellOperation::Workspace { .. }))
    {
        return Err("missing workspace".into());
    }
    let mut effects = reply(core, effects, json!("/tmp/index"))?;
    let setup = elapsed_cpu_ms(start)?;
    let mut begin = None;
    for (i, a) in native.iter_mut().enumerate() {
        if i == 1 {
            catalog.write(|tx| tx.seed_hits(0))?;
            begin = Some(cpu()?);
        }
        if !matches!(effects.as_slice(), [Effect::Io(r)]
            if matches!(&r.operation, ShellOperation::AppleExport { keys, .. } if keys == std::slice::from_ref(&a.key)))
        {
            return Err("unexpected export".into());
        }
        let resource = &mut a.resources[0];
        resource.sha1 = Some(format!("{i:040x}"));
        let file = TransferFile {
            signature: FileSignature {
                sha256: format!("{i:064x}"),
                bytes: resource.bytes.ok_or("missing size")?,
            },
            resource: resource.clone(),
            path: "/tmp/index/image".into(),
        };
        effects = reply(
            core,
            effects,
            json!(TransferBundle {
                assets: vec![a.clone()],
                files: vec![file]
            }),
        )?;
    }
    let elapsed = elapsed_cpu_ms(begin.ok_or("no checkpoint")?)?;
    let jobs = catalog.read(|tx| tx.pending_embeddings("fixture", 21))?;
    if jobs.len() != 20
        || jobs
            .iter()
            .zip(&native[1..])
            .any(|((_, _, a), b)| a.key != b.key || !a.fingerprints_complete())
    {
        return Err("checkpoint jobs missing".into());
    }
    Ok((setup, elapsed))
}

#[cfg(all(test, target_vendor = "apple"))]
#[test]
fn core_opens_without_assets_and_commits_favorite_and_twenty_jobs() -> BenchResult<()> {
    let report = core_bench(256)?;
    assert_eq!(report["core_start_asset_rows"], 0);
    Ok(())
}

#[test]
fn startup_trace_counts_asset_results_on_the_reader() -> BenchResult<()> {
    with_temp_root(|root| {
        let (catalog, _) = trace_asset_rows(|| Catalog::open(root));
        let catalog = catalog?;
        let mut assets = synthetic::gallery_batch(0, 2);
        for asset in &mut assets {
            asset.resources[0].sha1 = None;
        }
        catalog.write(|tx| {
            let scope = tx.scope(Provider::Apple, "apple")?;
            tx.upsert_assets(scope, &assets, Upsert::Verified)
        })?;
        let (result, rows) = trace_asset_rows(|| catalog.read(|tx| tx.index_page(0)));
        assert_eq!(rows, u64::try_from(result?.len())?);
        assert!(rows > 0);
        Ok(())
    })
}
