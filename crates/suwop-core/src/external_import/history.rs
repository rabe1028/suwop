use super::{ImportNotice, ImportPhase};
use crate::{
    app::{Gate, Model},
    domain::{AssetKey, Provider},
};

/// An account-bound opaque status for a result whose destination has not yet
/// entered the ordinary catalog. Never exposes resource names, hashes or IDs.
pub(crate) fn notices(model: &Model, ordinary: &[AssetKey]) -> Vec<ImportNotice> {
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
                && record.source_keys.iter().all(|k| ordinary.contains(k))
                && !record.destination_keys.iter().all(|k| ordinary.contains(k))
                && record.destination_keys.iter().all(|key| {
                    model
                        .catalog
                        .read(|tx| {
                            Ok(tx.fences(std::slice::from_ref(key))?.is_empty()
                                && (tx.asset(key)?.is_none() || ordinary.contains(key)))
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
