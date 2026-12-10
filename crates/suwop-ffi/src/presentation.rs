use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock, atomic::Ordering},
};
use suwop_core::{
    app::ViewModel,
    presentation::{PresentationInvalidations, PresentationRevision},
};

type Revisions = BTreeMap<u64, Option<Arc<PresentationRevision>>>;
static REVISIONS: OnceLock<Mutex<Revisions>> = OnceLock::new();
const UNAVAILABLE: &str = "写真の表示を更新できません。";

fn revisions() -> &'static Mutex<Revisions> {
    REVISIONS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

#[unsafe(no_mangle)]
pub extern "C" fn suwop_presentation_new() -> u64 {
    let Ok(mut revisions) = revisions().lock() else {
        return 0;
    };
    let id = crate::NEXT.fetch_add(1, Ordering::Relaxed);
    revisions.insert(id, None);
    id
}

#[unsafe(no_mangle)]
pub extern "C" fn suwop_presentation_drop(id: u64) {
    let retired = revisions()
        .lock()
        .ok()
        .and_then(|mut entries| entries.remove(&id));
    drop(retired);
}

pub fn record(id: u64, view: &ViewModel) -> Result<(), String> {
    let revision = Arc::new(PresentationRevision::from(view));
    let mut entries = revisions().lock().map_err(|_| UNAVAILABLE)?;
    let slot = entries
        .get_mut(&id)
        .filter(|slot| slot.is_none())
        .ok_or(UNAVAILABLE)?;
    *slot = Some(revision);
    Ok(())
}

fn compare(previous: Option<u64>, current: u64) -> Result<PresentationInvalidations, String> {
    let (previous, current) = {
        let entries = revisions().lock().map_err(|_| UNAVAILABLE)?;
        let get = |id| {
            entries
                .get(&id)
                .and_then(Option::as_ref)
                .cloned()
                .ok_or(UNAVAILABLE)
        };
        (previous.map(get).transpose()?, get(current)?)
    };
    Ok(current.invalidations(previous.as_deref()))
}

pub fn compare_input(input: &str) -> Result<serde_json::Value, String> {
    #[derive(serde::Deserialize)]
    struct Request {
        previous: Option<String>,
        current: String,
    }
    let request: Request = serde_json::from_str(input).map_err(|_| UNAVAILABLE)?;
    let parse = |id: String| id.parse().map_err(|_| UNAVAILABLE);
    let invalidations = compare(
        request.previous.map(parse).transpose()?,
        parse(request.current)?,
    )?;
    serde_json::to_value(invalidations).map_err(|_| UNAVAILABLE.into())
}

// Synthetic VRT views have no associated runtime projection.
pub fn import_fixture(input: &str) -> Result<serde_json::Value, String> {
    #[derive(serde::Deserialize)]
    struct Request {
        revision: String,
        view: ViewModel,
    }
    let request: Request = serde_json::from_str(input).map_err(|_| UNAVAILABLE)?;
    record(
        request.revision.parse().map_err(|_| UNAVAILABLE)?,
        &request.view,
    )?;
    Ok(serde_json::Value::Null)
}
