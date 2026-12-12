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
    let n = match input {
        "10000" => 10_000,
        "25000" => 25_000,
        "50000" => 50_000,
        "100000" => 100_000,
        _ => return Err("INVALID_BENCH_SIZE".into()),
    };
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
    library: &suwop_core::app::SavedLibrary,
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
