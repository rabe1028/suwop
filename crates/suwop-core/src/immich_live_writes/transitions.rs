//! Structural durable evolution, not proof of a live request/session/submission.
//! The future executor must additionally own the exact runtime cursor, fresh
//! contract/pair authority and private response/no-submission/JOIN witnesses.
use super::{Batch, Outcome, Validation, require, validate_library};
use crate::v6::Rows;

pub fn validate_transition(before: &Rows, after: &Rows) -> Validation {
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
pub(super) fn validate_live_transition(
    before: &super::LiveRows,
    after: &super::LiveRows,
) -> Validation {
    super::validate::validate_live(before)?;
    super::validate::validate_live(after)?;
    require(
        after.immich_live_operations.len() >= before.immich_live_operations.len()
            && after
                .immich_live_unstarted_closures
                .starts_with(&before.immich_live_unstarted_closures),
    )?;
    let mut outcome_changes = 0;
    for (old, new) in before
        .immich_live_operations
        .iter()
        .zip(&after.immich_live_operations)
    {
        if changed_outcome(old, new)? {
            outcome_changes += 1;
            require(
                outcome_changes <= 1
                    && super::references::original_continuation_open(before, &old.id),
            )?;
        }
    }
    if outcome_changes != 0 {
        // Never combine a result update with retirement, supersession, or a
        // newly persisted batch. Those decisions need the separately proven
        // durable predecessor, not an in-memory result in the same write.
        require(
            before.immich_live_operations.len() == after.immich_live_operations.len()
                && before.immich_live_unstarted_closures.len()
                    == after.immich_live_unstarted_closures.len(),
        )?;
    }
    for new in &after.immich_live_operations[before.immich_live_operations.len()..] {
        initial_intent(new)?;
    }
    Ok(())
}
pub(crate) fn changed_outcome(old: &Batch, new: &Batch) -> Result<bool, String> {
    let mut outcome_changes = 0;
    require(
        old.id == new.id
            && old.format_version == new.format_version
            && old.intent == new.intent
            && old.steps.len() == new.steps.len(),
    )?;
    for (prior, next) in old.steps.iter().zip(&new.steps) {
        require(prior.id == next.id && prior.resource_id == next.resource_id)?;
        if prior.outcome != next.outcome {
            // Applied/readback must be durable in its OWN transition before
            // the next Unknown intent is even eligible to be persisted.
            // Adding an Accepted204 to Unknown counts as an outcome change.
            outcome_changes += 1;
            require(outcome_changes <= 1)?;

            require(outcome(&prior.outcome, &next.outcome))?;
        }
    }
    Ok(outcome_changes != 0)
}
pub(crate) fn initial_intent(batch: &Batch) -> Validation {
    let Some((first, remainder)) = batch.steps.split_first() else {
        return Err(super::INVALID.into());
    };
    require(
        matches!(&first.outcome, Outcome::Unknown { accepted: None, .. })
            && remainder
                .iter()
                .all(|s| matches!(s.outcome, Outcome::NotStarted)),
    )
}
fn outcome(prior: &Outcome, next: &Outcome) -> bool {
    match (prior, next) {
        (Outcome::NotStarted, Outcome::Unknown { accepted: None, .. }) => true,
        (
            Outcome::Unknown {
                attempt_id: old,
                accepted: None,
            },
            Outcome::Unknown {
                attempt_id: new,
                accepted: Some(_),
            }
            | Outcome::NotApplied {
                attempt_id: new, ..
            },
        ) => old == new,
        (
            Outcome::Unknown {
                attempt_id: old,
                accepted: prior_receipt,
            },
            Outcome::Applied {
                attempt_id: new,
                accepted,
                ..
            },
        ) => {
            old == new
                && prior_receipt
                    .as_ref()
                    .is_none_or(|receipt| receipt == accepted)
        }
        _ => false,
    }
}
