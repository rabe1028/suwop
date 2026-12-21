//! Incremental original checksums. No file, path, chunk queue or library
//! runtime lock is involved. Swift owns a handle for exactly one resource.
use super::{BTreeMap, CString, Digest, Mutex, NEXT, OnceLock, Ordering, c_char, hex};

#[derive(Default)]
struct Stream {
    hash: sha1::Sha1,
    bytes: u64,
}
fn streams() -> &'static Mutex<BTreeMap<u64, Stream>> {
    static STREAMS: OnceLock<Mutex<BTreeMap<u64, Stream>>> = OnceLock::new();
    STREAMS.get_or_init(Mutex::default)
}

#[unsafe(no_mangle)]
pub extern "C" fn suwop_fingerprint_new() -> u64 {
    let Ok(mut registry) = streams().lock() else {
        return 0;
    };
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    registry.insert(id, Stream::default());
    id
}

/// # Safety
/// The caller lends a contiguous, initialized buffer of `len` bytes until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn suwop_fingerprint_feed(handle: u64, bytes: *const u8, len: usize) -> u8 {
    if bytes.is_null() || len > isize::MAX as usize {
        return 0;
    }
    let Ok(mut registry) = streams().lock() else {
        return 0;
    };
    let Some(stream) = registry.get_mut(&handle) else {
        return 0;
    };
    let Some(count) = stream.bytes.checked_add(len as u64) else {
        return 0;
    };
    // SAFETY: this borrow is scoped to the synchronous call described above.
    stream
        .hash
        .update(unsafe { std::slice::from_raw_parts(bytes, len) });
    stream.bytes = count;
    1
}

/// Returns owned JSON to be freed once with `suwop_free`, or null on failure.
#[unsafe(no_mangle)]
pub extern "C" fn suwop_fingerprint_finish(handle: u64) -> *mut c_char {
    let stream = streams()
        .lock()
        .ok()
        .and_then(|mut streams| streams.remove(&handle));
    let Some(stream) = stream.filter(|stream| stream.bytes > 0) else {
        return std::ptr::null_mut();
    };
    let value = serde_json::json!({"bytes": stream.bytes, "sha1": hex(&stream.hash.finalize())});
    CString::new(value.to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn suwop_fingerprint_drop(handle: u64) {
    if let Ok(mut streams) = streams().lock() {
        streams.remove(&handle);
    }
}
