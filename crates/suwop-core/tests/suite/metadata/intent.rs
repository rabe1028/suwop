use super::*;
use suwop_core::metadata::{MetadataEdit, MetadataOutcome, MetadataRecord};
use suwop_repository::{
    CommitError, StoreError,
    fixture::{UnknownCommit, fail_journal},
    journal::JournalFamily,
};
const ID: &str = "bbbbcccc-dddd-4eee-8fff-111122223333";
fn attempt(core: &TestCore, native: &mut DurableMetadataNative) -> Result<(), String> {
    run_durable_metadata(
        core,
        native,
        Event::EditMetadata {
            keys: vec![native.current.key.clone()],
            edit: MetadataEdit::Location {
                latitude: "35".into(),
                longitude: "139".into(),
            },
            id: ID.into(),
        },
    )
}
#[test]
fn rejected_initial_intent_never_becomes_a_later_durable_unknown() -> Result<(), String> {
    let c = core(Provider::Apple, ScanAccess::Full);
    let mut native = DurableMetadataNative::new();
    c.reject(JournalFamily::Metadata, 1);
    attempt(&c, &mut native)?;
    assert_eq!(native.writes, 0);
    assert!(
        c.catalog
            .read(|tx| tx.journal::<MetadataRecord>(ID))
            .map_err(|e| e.to_string())?
            .is_none()
    );
    attempt(&c, &mut native)?;
    assert_eq!(native.writes, 1);
    Ok(())
}
#[test]
fn only_an_exact_landed_attempt_can_authorize_after_a_lost_ack() -> Result<(), String> {
    for (fault, writes) in [
        (UnknownCommit::Missing, 0),
        (UnknownCommit::OtherAttempt, 0),
        (UnknownCommit::Landed, 1),
    ] {
        let c = core(Provider::Apple, ScanAccess::Full);
        c.catalog.unknown_commit(fault).map_err(|e| e.to_string())?;
        let mut native = DurableMetadataNative::new();
        attempt(&c, &mut native)?;
        assert_eq!(native.writes, writes);
        if writes == 1 {
            assert_eq!(
                native.disk.ok_or("journal")?.metadata_operations[0].outcome,
                MetadataOutcome::VerifiedApplied
            );
        }
    }
    Ok(())
}
#[test]
fn unreadable_intent_fences_the_session_until_reopen() -> Result<(), String> {
    let c = core(Provider::Apple, ScanAccess::Full);
    let mut native = DurableMetadataNative::new();
    fail_journal(
        &c.catalog,
        JournalFamily::Metadata,
        1,
        CommitError::Unknown(StoreError::Storage),
    );
    attempt(&c, &mut native)?;
    assert_eq!(native.writes, 0);
    let held = || {
        c.catalog
            .read(|tx| tx.session_keys(suwop_repository::fences::FenceKind::MetadataIntentHold))
            .map_err(|e| e.to_string())
    };
    assert!(held()?.contains(&native.current.key));
    attempt(&c, &mut native)?;
    assert_eq!(native.writes, 0);
    c.catalog.recover_open().map_err(|e| e.to_string())?;
    assert!(held()?.is_empty());
    Ok(())
}
#[test]
fn interrupted_metadata_submission_survives_recovery_and_is_never_replayed() -> Result<(), String> {
    let c = core(Provider::Apple, ScanAccess::Full);
    let mut native = DurableMetadataNative::new();
    native.fail_write = true;
    attempt(&c, &mut native)?;
    c.catalog.recover_open().map_err(|e| e.to_string())?;
    assert_eq!(
        c.catalog
            .read(|tx| tx.journal::<MetadataRecord>(ID))
            .map_err(|e| e.to_string())?
            .ok_or("journal")?
            .value
            .outcome,
        MetadataOutcome::SubmittedUnknown
    );
    attempt(&c, &mut native)?;
    assert_eq!(native.writes, 1);
    Ok(())
}
