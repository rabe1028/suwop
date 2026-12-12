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
        let roster: Vec<_> = model
            .state
            .snapshots
            .iter()
            .map(|s| (s.provider, s.scope.clone(), s.access))
            .collect();
        let apple_ok = model.ready
            && roster.iter().any(|(provider, name, access)| {
                *provider == Provider::Apple
                    && *name == model.state.apple_scope
                    && *access != ScanAccess::Unavailable
            });
        Self {
            apple_ok,
            verified_trash: model
                .state
                .trash
                .as_ref()
                .filter(|t| t.verified)
                .map(|t| t.scope.clone()),
            roster: Arc::new(roster),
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
