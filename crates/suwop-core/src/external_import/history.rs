use super::{ImportNotice, ImportPhase};
use crate::{
    app::{Gate, Model},
    domain::{AssetKey, Provider},
};

/// An account-bound opaque status for a result whose destination has not yet
/// entered the ordinary catalog. Never exposes resource names, hashes or IDs.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn notices(model: &Model, ordinary: &[AssetKey]) -> Vec<ImportNotice> {
    notices_for(model, |key| ordinary.contains(key))
}

pub(crate) fn current_notices(model: &Model) -> Vec<ImportNotice> {
    let session = crate::session::SessionSnapshot::from_model(model);
    notices_for(model, |key| {
        session.ready
            && session.roster.iter().any(|(provider, scope, access)| {
                *provider == key.provider
                    && scope == &key.scope
                    && *access != crate::domain::ScanAccess::Unavailable
            })
            && model
                .catalog
                .read(|tx| {
                    Ok(tx.visible_id(key, session.apple_ok)?.is_some()
                        && tx.asset(key)?.is_some_and(|a| a.content_visible()))
                })
                .unwrap_or(false)
    })
}
fn notices_for(model: &Model, visible: impl Fn(&AssetKey) -> bool) -> Vec<ImportNotice> {
    let scope = model.roster().apple_scope;
    let can_inspect = !model.write_gate().blocks(Gate::LibraryWorkflow);
    crate::journal_store::imports(model)
        .iter()
        .filter(|record| {
            let current = match record.destination {
                Provider::Apple => record.destination_scope == scope,
                Provider::Immich => model
                    .session
                    .as_ref()
                    .is_some_and(|s| s.scope == record.destination_scope),
                Provider::Amazon => false,
            };
            current
                && record.source_keys.iter().all(&visible)
                && !record.destination_keys.iter().all(&visible)
                && record.destination_keys.iter().all(|key| {
                    let present = visible(key);
                    model
                        .catalog
                        .read(|tx| {
                            Ok(tx.fences(std::slice::from_ref(key))?.is_empty()
                                && (tx.asset(key)?.is_none() || present))
                        })
                        .unwrap_or(false)
                })
        })
        .map(|record| ImportNotice {
            id: record.id.clone(),
            phase: record.phase,
            can_inspect: can_inspect
                && matches!(
                    record.phase,
                    ImportPhase::Uncertain | ImportPhase::Submitting
                )
                && record.created.is_some()
                && !record.destination_keys.is_empty(),
        })
        .collect()
}
