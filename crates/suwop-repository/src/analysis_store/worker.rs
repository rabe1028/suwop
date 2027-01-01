//! Native workers retire when idle. Wake delivery and retirement share one lock.
use crate::analysis_store::{Result, Store, error};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, mpsc},
    time::Duration,
};
type Workers = BTreeMap<PathBuf, mpsc::SyncSender<()>>;
static WORKERS: OnceLock<Mutex<Workers>> = OnceLock::new();
// Catalog-wide failures may not belong to a generation or have a writable database.
static FAILURES: Mutex<BTreeMap<PathBuf, &'static str>> = Mutex::new(BTreeMap::new());
pub(crate) const STEP_FAILURE: &str = "Analysis worker step failed";

pub(crate) fn failure(root: &Path) -> Option<&'static str> {
    FAILURES.lock().ok()?.get(root).copied()
}

fn drain(path: &Path) -> std::result::Result<(), &'static str> {
    let mut store =
        Store::open_existing(path).map_err(|_| "Analysis worker could not open catalog")?;
    while store.step().map_err(|_| STEP_FAILURE)? {}
    Ok(())
}

fn log_bytes(root: &Path) -> u64 {
    std::fs::metadata(root.join("catalog.sqlite3-wal")).map_or(0, |file| file.len())
}

/// The log keeps its largest size until someone truncates it. False while someone reads it.
fn settle(root: &Path) -> bool {
    log_bytes(root) == 0
        || Store::open_existing(root)
            .and_then(|store| store.release_log())
            .unwrap_or(true)
}

pub fn wake(root: &Path) -> Result<()> {
    let root = root.canonicalize().map_err(error)?;
    let registry = WORKERS.get_or_init(Mutex::default);
    let mut workers = registry.lock().map_err(error)?;
    if let Some(sender) = workers.get(&root) {
        match sender.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => return Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => {
                workers.remove(&root);
            }
        }
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    let path = root.clone();
    std::thread::Builder::new()
        .name("suwop-analysis".into())
        .spawn(move || {
            let mut patience = 5;
            loop {
                let outcome = drain(&path);
                if let Ok(mut failures) = FAILURES.lock() {
                    match outcome {
                        Ok(()) => failures.remove(&path),
                        Err(message) => failures.insert(path.clone(), message),
                    };
                }
                if receiver.recv_timeout(Duration::from_secs(2)).is_ok() {
                    continue;
                }
                if !settle(&path) && patience > 0 {
                    patience -= 1;
                    continue;
                }
                // A wake arriving before retirement is consumed; a later wake starts
                // a new worker. No caller waits for an index operation under this lock.
                if let Ok(mut workers) = registry.lock() {
                    if receiver.try_recv().is_ok() {
                        continue;
                    }
                    workers.remove(&path);
                }
                return;
            }
        })
        .map_err(error)?;
    workers.insert(root, sender);
    Ok(())
}
