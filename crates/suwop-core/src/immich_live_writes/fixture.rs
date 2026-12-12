use super::{
    LiveRows, Validation, define, references, require, transitions::validate_live_transition,
    validate::batches,
};
use crate::app::CatalogFixture;
use std::collections::BTreeSet;

impl From<&CatalogFixture> for LiveRows {
    fn from(rows: &CatalogFixture) -> Self {
        Self {
            immich_live_operations: rows.immich_live_operations.clone(),
            immich_live_unstarted_closures: rows.immich_live_unstarted_closures.clone(),
            immich_visibility_operations: rows.immich_visibility_operations.clone(),
            protected_entries: rows.protected_entries.clone(),
        }
    }
}
#[must_use]
pub fn original_continuation_open(state: &CatalogFixture, id: &str) -> bool {
    validate_library(state).is_ok() && references::original_continuation_open(&state.into(), id)
}
pub fn validate_library(state: &CatalogFixture) -> Validation {
    crate::connections::validate_roster(&state.into())?;
    crate::metadata::validate_records(&state.metadata_operations)?;
    let mut ids = BTreeSet::new();
    for record in &state.external_imports {
        record.validate()?;
        define(&mut ids, &record.id)?;
    }

    for record in &state.metadata_operations {
        define(&mut ids, &record.id)?;
    }

    for op in &state.apple_visibility_operations {
        crate::apple_visibility::validate_operation(op, &state.apple_scope)?;
    }
    for op in &state.immich_visibility_operations {
        crate::immich_visibility::validate_operation(op)?;
    }
    for id in state
        .apple_visibility_operations
        .iter()
        .map(|op| &op.id)
        .chain(state.immich_visibility_operations.iter().map(|op| &op.id))
    {
        define(&mut ids, id)?;
    }
    batches(&state.into(), ids)
}
pub fn validate_transition(before: &CatalogFixture, after: &CatalogFixture) -> Validation {
    require(
        before.schema_version == super::CURRENT_SCHEMA_VERSION
            && after.schema_version == super::CURRENT_SCHEMA_VERSION,
    )?;
    validate_library(before)?;
    validate_library(after)?;
    crate::external_import::validate_transition(&before.external_imports, &after.external_imports)?;
    crate::metadata::validate_record_transition(
        &before.metadata_operations,
        &after.metadata_operations,
    )?;
    validate_live_transition(&before.into(), &after.into())
}
