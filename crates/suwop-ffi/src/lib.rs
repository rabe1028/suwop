//! A small JSON C ABI, isolated from the safe, effect-driven domain crate.
//! Handles are registry IDs, never native pointers. Calls on each handle are serialized.
#![allow(unsafe_code)]

use crux_core::{
    Core,
    bridge::{Bridge, JsonFfiFormat},
};
use md5::Digest as _;
use serde_json::{Value, json, value::RawValue};
use sha1::Digest;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{CStr, CString, c_char},
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use suwop_core::{
    app::ShellFailure,
    domain::{AppleFacts, FileSignature, StoredAsset, describe_apple, hex},
    workflow::HashResult,
};

fn verify_current_media_input(input: &str) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Check {
        expected: suwop_core::domain::StoredAsset,
        export: suwop_core::sharing::CurrentMediaExport,
        directory: String,
        remove_location: bool,
    }
    let check: Check = serde_json::from_str(input).map_err(|e| e.to_string())?;
    suwop_core::sharing::verify_current_media(
        &check.expected,
        &check.export,
        &check.directory,
        check.remove_location,
    )?;
    Ok(Value::Bool(true))
}

#[cfg(feature = "perf")]
pub mod catalog_perf;
mod fingerprint;
mod input_limits;
#[cfg(test)]
mod live_journal_tests;
mod projection;
mod query;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
const PANIC_INPUT: &str = "suwop-ffi test panic";
struct Runtime {
    bridge: Bridge<projection::ProjectionApp, JsonFfiFormat>,
    query: projection::Query,
    scan_replies: BTreeSet<u32>,
}
type CoreRegistry = BTreeMap<u64, Arc<Mutex<Option<Runtime>>>>;
static CORES: OnceLock<Mutex<CoreRegistry>> = OnceLock::new();
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
type Cancellations = BTreeMap<u64, Arc<AtomicBool>>;
static CANCELLATIONS: OnceLock<Mutex<Cancellations>> = OnceLock::new();
fn cancellations() -> &'static Mutex<Cancellations> {
    CANCELLATIONS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

#[unsafe(no_mangle)]
pub extern "C" fn suwop_hash_new() -> u64 {
    let Ok(mut registry) = cancellations().lock() else {
        return 0;
    };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    registry.insert(id, Arc::new(AtomicBool::new(false)));
    id
}
#[unsafe(no_mangle)]
pub extern "C" fn suwop_hash_cancel(handle: u64) {
    if let Ok(registry) = cancellations().lock()
        && let Some(flag) = registry.get(&handle)
    {
        flag.store(true, Ordering::Release);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn suwop_hash_drop(handle: u64) {
    if let Ok(mut registry) = cancellations().lock() {
        registry.remove(&handle);
    }
}
fn cores() -> &'static Mutex<CoreRegistry> {
    CORES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

#[cfg(test)]
fn register_core(model: suwop_core::app::Model) -> Result<u64, String> {
    register(model, None)
}
fn register(model: suwop_core::app::Model, reader: Option<query::Reader>) -> Result<u64, String> {
    let slot = Arc::new(Mutex::new(Some(Runtime::new(model, reader.as_ref()))));
    let mut registry = cores().lock().map_err(|_| "Rust bridge lock failed")?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if let Some(reader) = reader {
        query::register(id, reader)?;
    }
    registry.insert(id, slot);
    Ok(id)
}
impl Runtime {
    fn new(model: suwop_core::app::Model, reader: Option<&query::Reader>) -> Self {
        let query = Arc::default();
        Self {
            bridge: Bridge::new(Core::new_with(
                projection::ProjectionApp::new(Arc::clone(&query)).with_reader(reader.cloned()),
                model,
            )),
            query,
            scan_replies: BTreeSet::new(),
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn suwop_drop(handle: u64) {
    query::remove(handle);
    let slot = cores()
        .lock()
        .ok()
        .and_then(|mut registry| registry.remove(&handle));
    let retired = slot.and_then(|slot| slot.lock().ok()?.take());
    drop(retired);
}

const BRIDGE_FAILURE: &str = "Rust bridge failed. No operation will be retried automatically.";

enum CallFailure {
    Shell(ShellFailure),
    Retired(&'static str),
}

impl From<String> for CallFailure {
    fn from(message: String) -> Self {
        Self::Shell(message.into())
    }
}

impl From<ShellFailure> for CallFailure {
    fn from(failure: ShellFailure) -> Self {
        Self::Shell(failure)
    }
}

impl CallFailure {
    #[cfg(test)]
    fn into_message(self) -> String {
        match self {
            Self::Shell(failure) => failure.into(),
            Self::Retired(message) => message.into(),
        }
    }
}

fn with_runtime<T>(
    handle: u64,
    work: impl FnOnce(&mut Runtime) -> Result<T, String>,
) -> Result<T, CallFailure> {
    const INVALID_HANDLE: CallFailure = CallFailure::Retired("Invalid core handle");
    let slot = cores()
        .lock()
        .map_err(|_| "Rust bridge lock failed".to_owned())?
        .get(&handle)
        .cloned()
        .ok_or(INVALID_HANDLE)?;
    let mut slot = slot
        .lock()
        .map_err(|_| "Rust runtime lock failed".to_owned())?;
    let runtime = slot.as_mut().ok_or(INVALID_HANDLE)?;
    if let Ok(result) = catch_unwind(AssertUnwindSafe(|| work(runtime))) {
        result.map_err(Into::into)
    } else {
        // Don't release the lock with a live model that an already queued call could reuse.
        let retired = slot.take();
        drop(slot);
        suwop_drop(handle);
        drop(retired);
        Err(CallFailure::Retired(BRIDGE_FAILURE))
    }
}

#[cfg(any(feature = "perf", test))]
static CALL_BYTES: Mutex<BTreeMap<u32, Vec<[usize; 2]>>> = Mutex::new(BTreeMap::new());

/// # Safety
/// `input` is null or a valid, NUL-terminated UTF-8 C string for the duration of the call.
/// The returned allocation belongs to the caller and must be freed once with `suwop_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn suwop_call(handle: u64, action: u32, input: *const c_char) -> *mut c_char {
    #[cfg(feature = "perf")]
    let request = std::sync::atomic::AtomicUsize::new(0);
    let result = catch_unwind(|| {
        let text = if input.is_null() {
            ""
        } else {
            // SAFETY: the C ABI caller supplies the valid string specified above.
            unsafe { CStr::from_ptr(input) }
                .to_str()
                .map_err(|_| "Invalid UTF-8".to_owned())?
        };
        #[cfg(feature = "perf")]
        request.store(text.len(), Ordering::Relaxed);
        input_limits::admit_envelope(action, text.len())?;
        respond(handle, action, text)
    });
    let mut envelope = match result {
        Ok(Ok(value)) => value_envelope(&value),
        Ok(Err(CallFailure::Shell(failure @ ShellFailure::Cancelled))) => {
            json!({"failure": failure}).to_string().into_bytes()
        }
        Ok(Err(CallFailure::Shell(ShellFailure::Failed(error)))) => error_envelope(&error),
        Ok(Err(CallFailure::Retired(error))) => {
            json!({"error":error,"inputRejected":false,"runtimeRetired":true})
                .to_string()
                .into_bytes()
        }
        Err(_) => json!({"error":BRIDGE_FAILURE}).to_string().into_bytes(),
    };
    if let Some(reader) = query::lookup(handle) {
        envelope.pop();
        envelope
            .extend_from_slice(format!(",\"catalogSeq\":{}}}", reader.catalog.seq().0).as_bytes());
    }
    #[cfg(feature = "perf")]
    if action != u32::MAX
        && let Ok(mut calls) = CALL_BYTES.lock()
    {
        calls
            .entry(action)
            .or_default()
            .push([request.load(Ordering::Relaxed), envelope.len()]);
    }
    CString::new(envelope).map_or(std::ptr::null_mut(), CString::into_raw)
}

#[test]
fn call_bytes_are_only_recorded_in_perf_builds() -> Result<(), String> {
    let action = u32::MAX - 1;
    // SAFETY: the literal is a live C string and the response is freed once.
    let length = unsafe {
        let reply = suwop_call(0, action, c"null".as_ptr());
        assert!(!reply.is_null());
        let length = CStr::from_ptr(reply).to_bytes().len();
        suwop_free(reply);
        length
    };
    let calls = CALL_BYTES.lock().map_err(|_| BRIDGE_FAILURE.to_owned())?;
    assert_eq!(
        calls.get(&action),
        cfg!(feature = "perf").then_some(&vec![[4, length]])
    );
    Ok(())
}
/// Wraps already-serialized JSON without decoding it again. Large library views stay
/// one serde pass instead of serialize, parse into `Value` and serialize again.
fn value_envelope(value: &[u8]) -> Vec<u8> {
    const PREFIX: &[u8] = br#"{"value":"#;
    let mut envelope = Vec::with_capacity(PREFIX.len() + value.len() + 2);
    envelope.extend_from_slice(PREFIX);
    envelope.extend_from_slice(value);
    envelope.push(b'}');
    envelope
}
fn error_envelope(error: &str) -> Vec<u8> {
    json!({"inputRejected": error == input_limits::ERROR, "error":error})
        .to_string()
        .into_bytes()
}
fn respond(handle: u64, action: u32, input: &str) -> Result<Vec<u8>, CallFailure> {
    let value = match action {
        #[cfg(feature = "perf")]
        246 => catalog_perf::run(input)?,
        #[cfg(feature = "perf")]
        247 | 248 => query::performance(handle, action, input)
            .map_err(|_| "Gallery fixture failed".to_owned())?,
        #[cfg(feature = "perf")]
        u32::MAX => {
            let mut calls = CALL_BYTES.lock().map_err(|_| BRIDGE_FAILURE.to_owned())?;
            return serde_json::to_vec(&json!({
                "calls": std::mem::take(&mut *calls),
                "commitMs": suwop_repository::Catalog::take_commit_ms()
            }))
            .map_err(|_| BRIDGE_FAILURE.to_owned().into());
        }
        4 => hash_file(input, hash_reader)?,
        21 => hash_file(input, hash_amazon_reader)?,
        30 => hash_file(input, hint_checksum)?,
        3..=15 | 20..=24 | 29 | 31 => execute(action, input)?,
        _ => return execute_core(handle, action, input),
    };
    serde_json::to_vec(&value).map_err(|e| e.to_string().into())
}
/// # Safety
/// `value` is null or a live allocation returned by `suwop_call`; call exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn suwop_free(value: *mut c_char) {
    if !value.is_null() {
        // SAFETY: ownership is returned once by the caller according to the ABI contract.
        drop(unsafe { CString::from_raw(value) });
    }
}
fn plan_digest(input: &str) -> Result<Value, String> {
    // Hash exactly the bytes that the shell will parse, never reopen the path.
    let plan: String = serde_json::from_str(input).map_err(|_| input_limits::ERROR)?;
    if plan.len() > 1_048_576 || !plan.is_ascii() {
        return Err(input_limits::ERROR.into());
    }
    Ok(Value::String(hex(&sha2::Sha256::digest(plan.as_bytes()))))
}

fn execute(action: u32, input: &str) -> Result<Value, String> {
    match action {
        20 => {
            return suwop_core::amazon::utility(
                &serde_json::from_str(input).map_err(|_| "Amazon Photos要求が不正です。")?,
            );
        }
        31 => return plan_digest(input),
        23 => return verify_current_media_input(input),
        29 => return Ok(Value::Bool(suwop_core::workflow::APPLE_HISTORY_ENABLED)),
        24 => {
            let check: suwop_core::apple_write::AppleWriteCheck =
                serde_json::from_str(input).map_err(|error| error.to_string())?;
            check.validate()?;
            return Ok(Value::Bool(true));
        }
        22 => {
            #[derive(serde::Deserialize)]
            struct Check {
                snapshot: suwop_core::albums::AlbumSnapshot,
                expected: suwop_core::albums::AlbumSnapshot,
                edit: suwop_core::albums::CollectionEdit,
            }
            let check: Check = serde_json::from_str(input).map_err(|e| e.to_string())?;
            suwop_core::albums::validate_collection_request(
                &check.expected,
                &check.snapshot,
                &check.edit,
            )?;
            return Ok(Value::Bool(true));
        }
        3 if input.trim_start().starts_with('[') => {
            let facts: Vec<AppleFacts> = serde_json::from_str(input).map_err(|e| e.to_string())?;
            if facts.len() > 256 {
                return Err("Apple batch exceeds page size".into());
            }
            return serde_json::to_value(suwop_core::domain::describe_apple_page(facts))
                .map_err(|e| e.to_string());
        }
        3 => {
            return serde_json::to_value(describe_apple(
                serde_json::from_str(input).map_err(|e| e.to_string())?,
            ))
            .map_err(|e| e.to_string());
        }
        5 => return move_trash_check(input),
        13 => return ordinary_trash_check(input),
        14 => return apple_visibility_check(input),
        6 => {
            #[derive(serde::Deserialize)]
            struct Origins {
                first: String,
                second: String,
            }
            let urls: Origins = serde_json::from_str(input).map_err(|e| e.to_string())?;
            return Ok(Value::Bool(suwop_core::immich::same_origin(
                &urls.first,
                &urls.second,
            )));
        }
        7 => return thumbnail_request(input),
        8 => {
            let request: suwop_core::editing::EditDraftRequest =
                serde_json::from_str(input).map_err(|e| e.to_string())?;
            let draft = match request.command {
                Some(command) => request.draft.apply(command)?,
                None => request.draft,
            };
            return serde_json::to_value(draft.view()?).map_err(|e| e.to_string());
        }
        9 => {
            let payload: suwop_core::editing::AppleAdjustment =
                serde_json::from_str(input).map_err(|e| e.to_string())?;
            return Ok(Value::Bool(
                suwop_core::editing::decode_original_adjustment(&payload).is_some(),
            ));
        }
        10 => {
            let request: suwop_core::editing::EditingSourceCheck =
                serde_json::from_str(input).map_err(|e| e.to_string())?;
            suwop_core::editing::verify_edit_source(&request.expected, &request.fresh)?;
            return Ok(Value::Null);
        }
        11 => {
            let dimensions: suwop_core::editing::PixelSize =
                serde_json::from_str(input).map_err(|e| e.to_string())?;
            dimensions.validate()?;
            return Ok(Value::Null);
        }
        12 => {
            return color_plan(input);
        }
        15 => {
            return suwop_core::local_store::dispatch(
                suwop_core::local_store::Request::decode(input)
                    .map_err(|_| "カタログへの要求が不正です。")?,
            );
        }
        _ => {}
    }
    Err("Unknown bridge action".into())
}
fn execute_core(handle: u64, action: u32, input: &str) -> Result<Vec<u8>, CallFailure> {
    with_runtime(handle, |runtime| {
        // One synchronous Core turn includes every commit and the resulting
        // session publication. No guard survives the return of an IO request.
        let reader = matches!(action, 0 | 1)
            .then(|| query::lookup(handle))
            .flatten();
        let _publication = reader
            .as_ref()
            .map(|r| r.publication.write())
            .transpose()
            .map_err(|_| BRIDGE_FAILURE)?;
        execute_runtime(runtime, action, input)
    })
}

/// Returns the bridge's serialized JSON as is. Only effect lists are decoded, to record
/// core-issued scan replies; views are never parsed back into `Value`.
fn execute_runtime(runtime: &mut Runtime, action: u32, input: &str) -> Result<Vec<u8>, String> {
    let bridge = &runtime.bridge;
    let mut output = Vec::new();
    match action {
        0 => bridge
            .update(input.as_bytes(), &mut output)
            .map_err(|e| e.to_string())?,
        1 => {
            #[derive(serde::Deserialize)]
            struct Response<'a> {
                id: u32,
                #[serde(borrow)]
                response: &'a RawValue,
            }
            input_limits::admit_reply_input(&runtime.scan_replies, input)?;
            let response: Response<'_> = serde_json::from_str(input).map_err(|e| e.to_string())?;
            bridge
                .resolve(
                    crux_core::bridge::EffectId(response.id),
                    response.response.get().as_bytes(),
                    &mut output,
                )
                .map_err(|e| e.to_string())?;
            runtime.scan_replies.remove(&response.id);
        }
        2 => bridge.view(&mut output).map_err(|e| e.to_string())?,
        28 => {
            let request =
                serde_json::from_str(input).map_err(|_| "非公開の写真を取得できません。")?;
            *runtime.query.lock().map_err(|_| BRIDGE_FAILURE)? =
                Some(projection::Selection::Locked(request));
            let result = bridge.view(&mut output);
            *runtime.query.lock().map_err(|_| BRIDGE_FAILURE)? = None;
            result.map_err(|_| BRIDGE_FAILURE)?;
        }
        17 => {
            *runtime.query.lock().map_err(|e| e.to_string())? =
                Some(projection::Selection::Progress);
            let result = bridge.view(&mut output);
            *runtime.query.lock().map_err(|e| e.to_string())? = None;
            result.map_err(|e| e.to_string())?;
        }
        16 | 32 => {
            let keys = serde_json::from_str(input).map_err(|e| e.to_string())?;
            let selection = if action == 32 {
                projection::Selection::Trash(keys)
            } else {
                projection::Selection::Ordinary(keys)
            };
            *runtime.query.lock().map_err(|e| e.to_string())? = Some(selection);
            let result = bridge.view(&mut output);
            *runtime.query.lock().map_err(|e| e.to_string())? = None;
            result.map_err(|e| e.to_string())?;
        }
        19 => {
            #[derive(serde::Deserialize)]
            struct Query {
                ticket: Box<suwop_core::immich_live_writes::PairImageTicket>,
                phase: suwop_core::immich_live_writes::PairImagePhase,
            }
            let query: Query = serde_json::from_str(input).map_err(|e| e.to_string())?;
            *runtime.query.lock().map_err(|e| e.to_string())? =
                Some(projection::Selection::PairImage(query.ticket, query.phase));
            let result = bridge.view(&mut output);
            *runtime.query.lock().map_err(|e| e.to_string())? = None;
            result.map_err(|e| e.to_string())?;
        }
        _ => return Err("Unknown bridge action".into()),
    }
    #[cfg(test)]
    assert!(action != 2 || input != PANIC_INPUT, "{PANIC_INPUT}");
    if action == 0 || action == 1 {
        *runtime.query.lock().map_err(|e| e.to_string())? = Some(projection::Selection::Publish);
        let published = bridge.view(&mut Vec::new());
        *runtime.query.lock().map_err(|e| e.to_string())? = None;
        published.map_err(|e| e.to_string())?;
        let value: Value = serde_json::from_slice(&output).map_err(|e| e.to_string())?;
        input_limits::remember_replies(&mut runtime.scan_replies, &value);
    }
    Ok(output)
}

fn color_plan(input: &str) -> Result<Value, String> {
    let color: suwop_core::editing::ColorAdjustments =
        serde_json::from_str(input).map_err(|e| e.to_string())?;
    serde_json::to_value(color.native_plan()?).map_err(|e| e.to_string())
}
fn thumbnail_request(input: &str) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    struct Thumbnail {
        address: String,
        key: String,
        #[serde(default, rename = "allowHTTP")]
        allow_http: bool,
        #[serde(rename = "assetKey")]
        asset_key: suwop_core::domain::AssetKey,
        #[serde(rename = "expectedScope")]
        expected_scope: String,
        #[serde(default, rename = "identityProbe")]
        identity_probe: bool,
        #[serde(default)]
        identity: Option<suwop_core::immich::HttpResponse>,
        #[serde(default)]
        preview: bool,
        #[serde(default, rename = "missingStatus")]
        missing_status: Option<u16>,
        #[serde(default, rename = "dngHeader")]
        dng_header: Option<Vec<u8>>,
        #[serde(default)]
        metadata: Option<suwop_core::immich::HttpResponse>,
        #[serde(default)]
        version: Option<suwop_core::immich::Version>,
    }
    let request: Thumbnail = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let mut session = suwop_core::immich::Session::from_credentials(
        &request.address,
        &request.key,
        request.allow_http,
        request.version.unwrap_or(suwop_core::immich::Version {
            major: 2,
            minor: 0,
            patch: 0,
        }),
    )?;
    let (address, owner) = request
        .expected_scope
        .rsplit_once('#')
        .ok_or("Immich account scope is missing")?;
    suwop_core::immich::valid_id(owner)?;
    if request.asset_key.provider != suwop_core::domain::Provider::Immich
        || request.asset_key.scope != request.expected_scope
        || address != session.endpoint
    {
        return Err("Immich thumbnail account does not match".into());
    }
    suwop_core::immich::valid_id(&request.asset_key.asset_id)?;
    session.user_id = owner.into();
    session.scope.clone_from(&request.expected_scope);
    if request.identity_probe {
        return serde_json::to_value(session.request("users/me", "GET", None))
            .map_err(|e| e.to_string());
    }
    let identity = request
        .identity
        .as_ref()
        .ok_or("Immich account must be freshly verified")?;
    suwop_core::immich::check_status(identity.status)?;
    if identity.body["id"].as_str() != Some(owner) {
        return Err("Immich authenticated account does not match".into());
    }
    let id = &request.asset_key.asset_id;
    if let Some(status) = request.missing_status {
        return serde_json::to_value(session.missing_preview_request(
            id,
            status,
            request.metadata.as_ref(),
            request.dng_header.as_deref(),
        )?)
        .map_err(|e| e.to_string());
    }
    serde_json::to_value(session.preview_request(id, request.preview)?).map_err(|e| e.to_string())
}
fn hash_file<T: serde::Serialize>(
    input: &str,
    read: impl FnOnce(std::fs::File, &AtomicBool) -> Result<T, ShellFailure>,
) -> Result<Value, ShellFailure> {
    #[derive(serde::Deserialize)]
    struct Input {
        path: String,
        cancellation: String,
    }
    let input: Input = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let id = input
        .cancellation
        .parse::<u64>()
        .map_err(|e| e.to_string())?;
    let flag = cancellations()
        .lock()
        .map_err(|_| "Cancellation lock failed")?
        .get(&id)
        .cloned()
        .ok_or("Invalid cancellation handle")?;
    check_cancelled(&flag)?;
    let file = std::fs::File::open(input.path).map_err(|_| "原本を読み出せません。".to_owned())?;
    serde_json::to_value(read(file, &flag)?).map_err(|e| e.to_string().into())
}
fn check_cancelled(flag: &AtomicBool) -> Result<(), ShellFailure> {
    if flag.load(Ordering::Acquire) {
        Err(ShellFailure::Cancelled)
    } else {
        Ok(())
    }
}
fn hash_chunks(
    mut file: impl Read,
    flag: &AtomicBool,
    mut update: impl FnMut(&[u8]),
) -> Result<u64, ShellFailure> {
    let mut count = 0;
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        check_cancelled(flag)?;
        let n = file
            .read(&mut buffer)
            .map_err(|_| "原本を読み出せません。".to_owned())?;
        check_cancelled(flag)?;
        if n == 0 {
            break;
        }
        update(&buffer[..n]);
        count += n as u64;
    }
    Ok(count)
}

// A candidate needs no SHA-256 transfer signature or Amazon MD5.
fn hint_checksum(file: impl Read, flag: &AtomicBool) -> Result<Value, ShellFailure> {
    let mut sha1 = sha1::Sha1::new();
    let bytes = hash_chunks(file, flag, |chunk| sha1.update(chunk))?;
    Ok(json!({"sha1": hex(&sha1.finalize()), "bytes": bytes}))
}

fn hash_reader(file: impl Read, flag: &AtomicBool) -> Result<HashResult, ShellFailure> {
    let mut sha1 = sha1::Sha1::new();
    let mut sha256 = sha2::Sha256::new();
    let bytes = hash_chunks(file, flag, |chunk| {
        sha1.update(chunk);
        sha256.update(chunk);
    })?;
    Ok(HashResult {
        sha1: hex(&sha1.finalize()),
        signature: FileSignature {
            sha256: hex(&sha256.finalize()),
            bytes,
        },
    })
}

fn hash_amazon_reader(
    file: impl Read,
    flag: &AtomicBool,
) -> Result<suwop_core::amazon::Hash, ShellFailure> {
    let mut sha1 = sha1::Sha1::new();
    let mut md5 = md5::Md5::new();
    let mut sha256 = sha2::Sha256::new();
    let count = hash_chunks(file, flag, |chunk| {
        sha1.update(chunk);
        md5.update(chunk);
        sha256.update(chunk);
    })?;
    Ok(suwop_core::amazon::Hash {
        md5: hex(&md5.finalize()),
        sha1: hex(&sha1.finalize()),
        signature: FileSignature {
            sha256: hex(&sha256.finalize()),
            bytes: count,
        },
    })
}

fn move_trash_check(input: &str) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    struct Check {
        saved: Vec<StoredAsset>,
        fresh: Vec<StoredAsset>,
    }
    let check: Check = serde_json::from_str(input).map_err(|e| e.to_string())?;
    suwop_core::domain::allow_deletion(&check.fresh)?;
    let revisions = |a: &[StoredAsset]| {
        a.iter()
            .map(|a| (a.key.clone(), a.revision.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    if revisions(&check.saved) != revisions(&check.fresh) {
        return Err("削除直前に写真の状態が変わりました。元データは残します。".into());
    }
    Ok(Value::Null)
}

fn ordinary_trash_check(input: &str) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    struct Check {
        saved: Vec<StoredAsset>,
        fresh: Vec<AppleFacts>,
    }
    let check: Check = serde_json::from_str(input).map_err(|e| e.to_string())?;
    suwop_core::trash::validate_ordinary_apple_trash(&check.saved, &check.fresh)?;
    Ok(Value::Null)
}

fn apple_visibility_check(input: &str) -> Result<Value, String> {
    #[derive(serde::Deserialize)]
    struct Check {
        request: suwop_core::apple_visibility::AppleVisibilityApply,
        fresh: suwop_core::apple_visibility::AppleVisibilityInspection,
    }
    let check: Check = serde_json::from_str(input).map_err(|e| e.to_string())?;
    suwop_core::apple_visibility::validate_apply(&check.request, &check.fresh)?;
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::{AtomicBool, Ordering, ShellFailure, check_cancelled, execute, hash_reader};
    use serde_json::{Value, json};
    use std::io::{self, Read};

    const ASSET_ID: &str = "11111111-1111-4111-8111-111111111111";
    const OWNER_ID: &str = "22222222-2222-4222-8222-222222222222";

    #[test]
    fn apple_batch_matches_single_record_policy_and_bounds() -> Result<(), String> {
        let facts: Vec<_> = suwop_core::synthetic::gallery_batch(0, 256)
            .into_iter()
            .enumerate()
            .map(|(index, asset)| {
                json!({
                    "asset":asset, "fullAccess":true, "canDelete":true, "shared":false,
                    "live":index % 2 == 0, "burst":false
                })
            })
            .collect();
        let batch = execute(3, &json!(facts).to_string())?;
        for (index, input) in facts.iter().enumerate() {
            assert_eq!(batch[index]["asset"], execute(3, &input.to_string())?);
        }
        assert!(execute(3, &json!(vec![&facts[0]; 257]).to_string()).is_err());
        Ok(())
    }

    fn thumbnail(address: &str, key: &str, allow_http: Option<bool>) -> Result<Value, String> {
        let mut input = thumbnail_input(address, key);
        if let Some(allow_http) = allow_http {
            input["allowHTTP"] = json!(allow_http);
        }
        execute(7, &input.to_string())
    }

    fn without_identity(input: &mut Value) {
        if let Some(object) = input.as_object_mut() {
            object.remove("identity");
        }
    }

    fn thumbnail_input(address: &str, key: &str) -> Value {
        let endpoint = suwop_core::immich::endpoint(address, true).unwrap_or_default();
        let scope = format!("{endpoint}#{OWNER_ID}");
        json!({
            "address": address,
            "key": key,
            "assetKey": {"provider": "immich", "scope": scope, "assetID": ASSET_ID},
            "expectedScope": scope,
            "identity": {"status": 200, "body": {"id": OWNER_ID}, "path": null},
        })
    }

    #[test]
    fn thumbnail_missing_derivative_requires_a_visible_unedited_owned_dng() -> Result<(), String> {
        let address = "https://photos.example/api";
        let mut input = thumbnail_input(address, "fixture-key");
        input["missingStatus"] = json!(404);
        let route = |value: &Value| execute(7, &value.to_string());
        let query = route(&input)?;
        assert_eq!(query["request"]["method"], "GET");
        assert_eq!(
            query["request"]["url"],
            format!("{address}/assets/{ASSET_ID}")
        );
        input["metadata"] = json!({"status":200,"body":{
            "id":ASSET_ID,"ownerId":OWNER_ID,"visibility":"timeline","type":"IMAGE",
            "originalFileName":"RAW.DnG","isEdited":false,"isOffline":false,"isTrashed":false
        }});
        for visibility in ["timeline", "archive"] {
            input["metadata"]["body"]["visibility"] = json!(visibility);
            let req = route(&input)?;
            assert_eq!(req["request"]["method"], "GET");
            assert_eq!(
                req["request"]["url"],
                format!("{address}/assets/{ASSET_ID}/original?edited=false")
            );
            assert_eq!(req["request"]["headers"]["Range"], "bytes=0-4095");
        }
        for (field, value) in [
            ("id", json!(OWNER_ID)),
            ("ownerId", json!(ASSET_ID)),
            ("visibility", json!("hidden")),
            ("visibility", json!("locked")),
            ("visibility", Value::Null),
            ("type", json!("VIDEO")),
            ("originalFileName", json!("RAW.dng.jpeg")),
            ("isEdited", json!(true)),
            ("isEdited", Value::Null),
            ("isOffline", json!(true)),
            ("isTrashed", json!(true)),
        ] {
            let mut altered = input.clone();
            altered["metadata"]["body"][field] = value;
            assert!(route(&altered).is_err(), "{field}");
        }
        for status in [200, 401, 403, 429, 503] {
            let mut altered = input.clone();
            altered["missingStatus"] = json!(status);
            assert!(route(&altered).is_err());
        }
        input["metadata"]["status"] = json!(403);
        assert!(route(&input).is_err());
        input["metadata"]["status"] = json!(200);
        without_identity(&mut input);
        assert!(route(&input).is_err());
        Ok(())
    }

    #[test]
    fn thumbnail_request_rejects_invalid_endpoints() {
        for address in ["not an endpoint", "https://photos.example/api?unexpected=1"] {
            assert!(thumbnail(address, "fixture-key", None).is_err());
        }
    }

    #[test]
    fn thumbnail_request_rejects_http_without_opt_in() {
        for allow_http in [None, Some(false)] {
            assert!(thumbnail("http://photos.example/api", "fixture-key", allow_http).is_err());
        }
    }

    #[test]
    fn thumbnail_request_rejects_empty_key() {
        assert!(thumbnail("https://photos.example/api", "", None).is_err());
    }

    #[test]
    fn thumbnail_request_rejects_malformed_key() {
        for key in ["fixture\rkey", "fixture\nkey"] {
            assert!(thumbnail("https://photos.example/api", key, None).is_err());
        }
    }

    #[test]
    fn thumbnail_request_accepts_https_and_opted_in_http() -> Result<(), String> {
        for (address, allow_http, endpoint) in [
            (
                "https://photos.example/api",
                None,
                "https://photos.example/api",
            ),
            (
                "http://photos.example/proxy/",
                Some(true),
                "http://photos.example/proxy/api",
            ),
        ] {
            let request = thumbnail(address, "fixture-key", allow_http)?;
            assert_eq!(request["method"], "GET");
            assert_eq!(
                request["url"],
                format!("{endpoint}/assets/{ASSET_ID}/thumbnail?size=thumbnail")
            );
            assert_eq!(request["headers"]["x-api-key"], "fixture-key");
        }
        Ok(())
    }

    #[test]
    fn thumbnail_request_is_the_preview_request_that_live_servers_are_tested_with()
    -> Result<(), String> {
        let address = "https://photos.example/api";
        for (major, minor, patch) in [(2, 7, 5), (3, 2, 4), (3, 3, 3)] {
            let version = suwop_core::immich::Version {
                major,
                minor,
                patch,
            };
            let mut input = thumbnail_input(address, "fixture-key");
            input["version"] = json!(version);
            let session = suwop_core::immich::Session::from_credentials(
                address,
                "fixture-key",
                false,
                version,
            )?;
            assert_eq!(
                execute(7, &input.to_string())?,
                json!(session.preview_request(ASSET_ID, false)?)
            );
        }
        Ok(())
    }

    #[test]
    fn thumbnail_routes_require_the_exact_freshly_authenticated_account() -> Result<(), String> {
        let address = "https://photos.example/api";
        let base = thumbnail_input(address, "fixture-key");
        let run = |edit: &dyn Fn(&mut Value)| {
            let mut input = base.clone();
            edit(&mut input);
            execute(7, &input.to_string())
        };
        assert!(run(&|_| {}).is_ok());
        let other = format!("{address}#33333333-3333-4333-8333-333333333333");
        assert!(run(&|i| i["expectedScope"] = json!(other)).is_err());
        assert!(run(&|i| i["assetKey"]["scope"] = json!(other)).is_err());
        assert!(
            run(&|i| {
                i["expectedScope"] = json!("https://other.example/api#".to_owned() + OWNER_ID);
                i["assetKey"]["scope"] = i["expectedScope"].clone();
            })
            .is_err()
        );
        assert!(run(&|i| i["assetKey"]["provider"] = json!("amazon")).is_err());
        assert!(run(&|i| i["assetKey"]["assetID"] = json!("not-an-id")).is_err());
        assert!(run(&|i| i["expectedScope"] = json!("https://photos.example/api")).is_err());
        assert!(run(&without_identity).is_err());
        assert!(run(&|i| i["identity"]["status"] = json!(401)).is_err());
        assert!(
            run(&|i| i["identity"]["body"]["id"] = json!("33333333-3333-4333-8333-333333333333"))
                .is_err()
        );
        let probe = run(&|i| {
            i["identityProbe"] = json!(true);
            without_identity(i);
        })?;
        assert_eq!(probe["method"], "GET");
        assert_eq!(probe["url"], "https://photos.example/api/users/me");
        assert_eq!(probe["headers"]["x-api-key"], "fixture-key");
        Ok(())
    }

    #[test]
    fn original_plan_digest_uses_decoded_ascii_bytes() -> Result<(), String> {
        assert_eq!(
            execute(31, r#""abc""#)?,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(execute(31, "[]").is_err());
        assert!(execute(31, r#""写真""#).is_err());
        Ok(())
    }

    #[test]
    fn hint_has_only_the_immich_checksum_and_length() -> Result<(), String> {
        let result = super::hint_checksum(io::Cursor::new(b"abc"), &AtomicBool::new(false))?;
        assert_eq!(
            result,
            serde_json::json!({"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d","bytes":3})
        );
        Ok(())
    }

    #[test]
    fn stream_hashes_have_the_expected_signatures() -> Result<(), String> {
        let result = hash_reader(io::Cursor::new(b"abc"), &AtomicBool::new(false))?;
        assert_eq!(result.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            result.signature.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(result.signature.bytes, 3);
        Ok(())
    }

    #[test]
    fn amazon_stream_hash_includes_md5_for_remote_integrity() -> Result<(), String> {
        let result = super::hash_amazon_reader(io::Cursor::new(b"abc"), &AtomicBool::new(false))?;
        assert_eq!(result.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(result.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            result.signature.sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        Ok(())
    }

    #[test]
    fn cancellation_stops_streaming_before_the_next_read() {
        struct Reader<'a> {
            flag: &'a AtomicBool,
            reads: usize,
        }
        impl Read for Reader<'_> {
            fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
                self.reads += 1;
                bytes[0] = b'x';
                self.flag.store(true, Ordering::Release);
                Ok(1)
            }
        }
        let flag = AtomicBool::new(false);
        let mut reader = Reader {
            flag: &flag,
            reads: 0,
        };
        assert!(matches!(
            hash_reader(&mut reader, &flag),
            Err(ShellFailure::Cancelled)
        ));
        assert_eq!(reader.reads, 1);
        assert!(check_cancelled(&flag).is_err());
    }
}
