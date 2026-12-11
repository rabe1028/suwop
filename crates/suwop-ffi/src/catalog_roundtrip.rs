#![allow(clippy::print_stdout)]

#[path = "../../suwop-local-store/tests/fixtures/fingerprint_batch.rs"]
mod fingerprint_batch;
#[path = "../../suwop-local-store/tests/fixtures/catalog.rs"]
mod fixture;

use super::{input_limits, suwop_call, suwop_free, value_envelope};
use crux_core::bridge::{EffectId, FfiFormat, JsonFfiFormat, Request as EffectRequest, Requests};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    collections::BTreeSet,
    ffi::{CStr, CString},
    fs,
    path::Path,
    time::Instant,
};
use suwop_core::{
    analysis::AnalysisBudget,
    app::{EffectFfi, SavedLibrary, ShellOperation, ShellResponse},
    domain::{FileSignature, TransferBundle, TransferFile},
    workflow,
};
use suwop_local_store::{Request, Store};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DB: &str = "catalog.sqlite3";
const ASSETS: u32 = 100_000;

thread_local! {
    static COUNTER: Cell<Option<(i64, i64)>> = const { Cell::new(None) };
}
struct Allocator;

fn account(bytes: usize, sign: i64) {
    let _ = COUNTER.try_with(|counter| {
        if let Some((live, peak)) = counter.get() {
            let live = live + i64::try_from(bytes).unwrap_or(i64::MAX) * sign;
            counter.set(Some((live, peak.max(live))));
        }
    });
}

// SAFETY: all operations forward the original pointers and layouts to System.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            account(layout.size(), 1);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        account(layout.size(), -1);
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if !pointer.is_null() {
            account(layout.size(), 1);
        }
        pointer
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let pointer = unsafe { System.realloc(pointer, layout, size) };
        if !pointer.is_null() {
            account(layout.size(), -1);
            account(size, 1);
        }
        pointer
    }
}

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

fn probe<T>(name: &str, memory: bool, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    if memory {
        COUNTER.set(Some((0, 0)));
    }
    let value = std::hint::black_box(f());
    if let Some((_, peak)) = COUNTER.replace(None) {
        println!("catalog,{name},rust_peak_bytes,{peak}");
    } else {
        println!(
            "catalog,{name},ms,{:.6}",
            start.elapsed().as_secs_f64() * 1e3
        );
    }
    value
}

fn copy_catalog(from: &Path, to: &Path) -> Result<()> {
    assert!(!from.join("catalog.sqlite3-wal").exists());
    fs::create_dir(to)?;
    fs::copy(from.join(DB), to.join(DB))?;
    Ok(())
}

fn encode_effect(state: ShellOperation) -> Result<Vec<u8>> {
    let mut output = Vec::new();
    JsonFfiFormat::serialize(
        &mut output,
        &Requests(vec![EffectRequest {
            id: EffectId(1),
            effect: EffectFfi::Io(state),
        }]),
    )?;
    Ok(output)
}

fn persist_input(root: &Path, bytes: &str) -> Result<CString> {
    // Swift Wire.encoder sorts "state" before "type", which makes admission scan the whole state.
    let root = serde_json::to_string(root)?;
    Ok(CString::new(format!(
        r#"{{"command":{{"state":{bytes},"type":"persist"}},"root":{root}}}"#
    ))?)
}

fn read_input(root: &Path) -> Result<CString> {
    Ok(CString::new(serde_json::to_vec(&json!({
        "command": {"type": "read"}, "root": root
    }))?)?)
}

fn admit(input: &CString) -> Result<&str> {
    let text = unsafe { CStr::from_ptr(input.as_ptr()) }.to_str()?;
    input_limits::admit_envelope(15, text.len())?;
    input_limits::admit_catalog_input(text)?;
    Ok(text)
}

fn validate_read(state: &SavedLibrary) {
    let assets = &state.snapshots[0].assets;
    assert_eq!(assets.len(), ASSETS as usize);
    assert!(
        assets[..fingerprint_batch::COUNT]
            .iter()
            .all(suwop_core::domain::StoredAsset::fingerprints_complete)
    );
    assert!(!assets[fingerprint_batch::COUNT].fingerprints_complete());
}

fn measure_persist(root: &Path, state: &SavedLibrary, memory: bool) -> Result<()> {
    let operation = probe("persist.core_clone", memory, || {
        ShellOperation::Persist(state.clone())
    });
    let effect = probe("persist.core_effect_serialize", memory, || {
        encode_effect(operation)
    })?;
    let _ = probe(
        "persist.core_effect_bookkeeping_frame",
        memory,
        || -> Result<_> {
            let value = serde_json::from_slice(&effect)?;
            input_limits::remember_replies(&mut BTreeSet::new(), &value);
            drop(value);
            Ok(CString::new(value_envelope(&effect))?)
        },
    )?;
    drop(effect);

    let state = serde_json::to_string(state)?;
    let input = persist_input(root, &state)?;
    let text = probe("persist.ffi_input_admission", memory, || admit(&input))?;
    let request = probe("persist.request_decode", memory, || Request::decode(text))?;
    let mut store = probe("persist.store_open", memory, || {
        Store::open(Path::new(&request.root))
    })?;
    let suwop_local_store::Command::Persist { state } = request.command else {
        return Err("expected persist command".into());
    };
    probe("persist.store_diff_write", memory, || store.persist(&state))?;
    probe("persist.store_release", memory, || {
        drop(state);
        drop(store);
    });
    probe("persist.ffi_output", memory, || -> Result<_> {
        Ok(CString::new(value_envelope(&serde_json::to_vec(
            &Value::Null,
        )?))?)
    })?;
    Ok(())
}

fn measure_read(root: &Path, memory: bool) -> Result<CString> {
    #[derive(Deserialize)]
    struct Reply<'a> {
        #[serde(borrow)]
        response: &'a RawValue,
    }

    let input = read_input(root)?;
    let mut store = probe("read.store_open", memory, || -> Result<_> {
        Ok(Store::open(Path::new(
            &Request::decode(admit(&input)?)?.root,
        ))?)
    })?;
    let state = probe("read.store_rows", memory, || store.read())?;
    validate_read(state.as_ref().ok_or("missing catalog")?);
    let tree = probe("read.rust_to_value", memory, || serde_json::to_value(state))?;
    probe("read.store_close", memory, || drop(store));
    // Prepare the equivalent RustRuntime.resolve input before consuming the response tree.
    let reply =
        serde_json::to_string(&json!({"id": 1, "response": {"error": null, "value": &tree}}))?;
    let bytes = probe("read.ffi_serialize", memory, || -> Result<_> {
        let output = serde_json::to_vec(&tree)?;
        drop(tree);
        Ok(output)
    })?;
    let framed = probe("read.ffi_output", memory, || {
        CString::new(value_envelope(&bytes))
    })?;
    drop(bytes);

    let value = probe("read.core_reply_decode", memory, || -> Result<_> {
        input_limits::admit_envelope(1, reply.len())?;
        input_limits::admit_reply_input(&BTreeSet::from([1]), &reply)?;
        let reply: Reply<'_> = serde_json::from_str(&reply)?;
        let response: ShellResponse = serde_json::from_str(reply.response.get())?;
        Ok(serde_json::from_value::<Value>(
            response.value.ok_or("missing reply")?,
        )?)
    })?;
    let state = probe("read.core_migrate", memory, || workflow::migrate(value))?;
    validate_read(&state);
    Ok(framed)
}

#[test]
#[ignore = "opt-in; run scripts/perf/catalog-roundtrip.sh"]
fn catalog_roundtrip() -> Result<()> {
    assert!(
        !std::hint::black_box(cfg!(debug_assertions)),
        "run with --release"
    );
    let directory = std::env::var("SUWOP_CATALOG_BENCH_DIR")?;
    let directory = Path::new(&directory);
    let runs = std::env::var("SUWOP_CATALOG_BENCH_RUNS")?.parse::<usize>()?;
    let seed = directory.join("seed");
    let mut state = fixture::state(ASSETS);
    fingerprint_batch::prepare(&mut state);
    {
        let mut store = Store::open(&seed)?;
        store.register(&fixture::model(), &AnalysisBudget::default())?;
        store.persist(&state)?;
    }
    fs::write(
        directory.join("scan.json"),
        serde_json::to_vec(&state.snapshots[0])?,
    )?;
    fingerprint_batch::change(&mut state);
    let state_json = serde_json::to_string(&state)?;
    println!("Catalog state bytes: {}", state_json.len());
    let effect = encode_effect(ShellOperation::Persist(state.clone()))?;
    fs::write(directory.join("effect.json"), value_envelope(&effect))?;
    let bundles: Vec<_> = state.snapshots[0].assets[..fingerprint_batch::COUNT]
        .iter()
        .map(|asset| TransferBundle {
            files: vec![TransferFile {
                resource: asset.resources[0].clone(),
                path: "/tmp/synthetic-index/original".into(),
                signature: FileSignature {
                    sha256: "a".repeat(64),
                    bytes: 123_456,
                },
            }],
            assets: vec![asset.clone()],
        })
        .collect();
    fs::write(
        directory.join("exports.json"),
        serde_json::to_vec(&bundles)?,
    )?;

    for run in 0..runs {
        for memory in [false, true] {
            let dir = directory.join(format!("rust-{run}-{memory}"));
            copy_catalog(&seed, &dir)?;
            measure_persist(&dir, &state, memory)?;
            let framed = measure_read(&dir, memory)?;
            let native = directory.join(format!("abi-{run}-{memory}"));
            copy_catalog(&seed, &native)?;
            let input = persist_input(&native, &state_json)?;
            let result = probe("persist.action15", memory, || unsafe {
                suwop_call(0, 15, input.as_ptr())
            });
            assert!(!result.is_null());
            // SAFETY: the result is live and returned to suwop_free exactly once.
            assert_eq!(
                unsafe { CStr::from_ptr(result) }.to_bytes(),
                br#"{"value":null}"#
            );
            unsafe { suwop_free(result) };
            let input = read_input(&native)?;
            let result = probe("read.action15", memory, || unsafe {
                suwop_call(0, 15, input.as_ptr())
            });
            assert!(!result.is_null());
            assert_eq!(unsafe { CStr::from_ptr(result) }, framed.as_c_str());
            unsafe { suwop_free(result) };
            if run == 0 && !memory {
                fs::write(directory.join("read.json"), framed.to_bytes())?;
            }
        }
    }
    Ok(())
}
