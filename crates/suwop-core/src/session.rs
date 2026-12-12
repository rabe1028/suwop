use crate::{
    domain::{Provider, ScanAccess},
    immich::Version,
};
use std::sync::Arc;
#[derive(Debug, Default)]
pub struct SessionSnapshot {
    pub current: u64,
    pub verified_trash: Option<String>,
    pub full: u64,
    pub apple_ok: bool,
    pub immich: Option<(String, Version)>,
    pub roster: Arc<Vec<(Provider, String, ScanAccess)>>,
    pub busy: bool,
    pub ready: bool,
    pub generations: [u64; 5],
    pub gate: WriteGateFlags,
}
#[derive(Debug, Default)]
pub struct WriteGateFlags {
    pub library_blocked: bool,
}
impl SessionSnapshot {
    #[must_use]
    pub fn from_model(model: &crate::app::Model) -> Self {
        use std::sync::atomic::Ordering::SeqCst;
        let roster = model.access.roster();
        let apple_ok = model.ready
            && roster.iter().any(|(provider, _, access)| {
                *provider == Provider::Apple && *access != ScanAccess::Unavailable
            });
        Self {
            apple_ok,
            verified_trash: model.access.verified_trash(),
            roster,
            immich: model
                .session
                .as_ref()
                .map(|s| (s.scope.clone(), s.version.clone())),
            busy: model.busy,
            ready: model.ready,
            gate: WriteGateFlags {
                library_blocked: model.write_gate().blocks(crate::app::Gate::LibraryWorkflow),
            },
            generations: [
                model.ordinary_generation.load(SeqCst),
                model.apple_generation.load(SeqCst),
                model.protection.generation.load(SeqCst),
                model.immich_locked.generation.load(SeqCst),
                model.immich_durable.archive.generation(),
            ],
            ..Default::default()
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "Only infallible standalone and Default constructors use this. FFI opens fallibly."
)]
pub(crate) fn temporary_catalog() -> Arc<suwop_catalog::Catalog> {
    suwop_catalog::Catalog::open_temp().expect("temporary catalog unavailable")
}

type Roster = Vec<(Provider, String, ScanAccess)>;

#[derive(Debug, Clone, Default)]
pub struct SessionAccess(
    Arc<std::sync::Mutex<Arc<Roster>>>,
    Arc<std::sync::atomic::AtomicBool>,
    Arc<std::sync::Mutex<Option<String>>>,
);

impl SessionAccess {
    pub(crate) fn verified_trash(&self) -> Option<String> {
        self.2.lock().ok()?.clone()
    }
    pub fn set_verified_trash(&self, scope: Option<String>) {
        if let Ok(mut current) = self.2.lock() {
            *current = scope;
        }
    }
    pub(crate) fn mark_uncertain(&self) {
        self.1.store(true, std::sync::atomic::Ordering::Release);
    }
    pub(crate) fn uncertain(&self) -> bool {
        self.1.load(std::sync::atomic::Ordering::Acquire)
    }
    fn roster(&self) -> Arc<Roster> {
        self.0.lock().map_or_default(|v| v.clone())
    }

    pub fn grant(&self, snapshot: &crate::domain::LibrarySnapshot) {
        if let Ok(mut roster) = self.0.lock() {
            let rows = Arc::make_mut(&mut roster);
            rows.retain(|(p, name, _)| *p != snapshot.provider || *name != snapshot.scope);
            rows.push((snapshot.provider, snapshot.scope.clone(), snapshot.access));
        }
    }

    pub(crate) fn revoke(
        &self,
        catalog: &suwop_catalog::Catalog,
        provider: Option<Provider>,
    ) -> Result<(), String> {
        if provider.is_none_or(|p| p == Provider::Immich) {
            self.set_verified_trash(None);
        }
        let mut roster = self.0.lock().map_err(|_| STORAGE_ERROR)?;
        let old = roster.clone();
        Arc::make_mut(&mut roster).retain(|(p, _, _)| provider.is_some_and(|v| v != *p));
        if old.len() == roster.len() {
            return Ok(());
        }
        catalog
            .write(|tx| {
                for (p, name, _) in old
                    .iter()
                    .filter(|(p, _, _)| provider.is_none_or(|v| v == *p))
                {
                    let scope = tx.scope(*p, name)?;
                    tx.set_full_access(scope, false)?;
                    if *p == Provider::Apple {
                        tx.set_apple_gate(false)?;
                    }
                }
                Ok(())
            })
            .map_err(|_| STORAGE_ERROR)?;
        Ok(())
    }
}
pub(crate) const STORAGE_ERROR: &str = "写真の一覧を保存できませんでした。";
