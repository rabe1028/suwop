use std::collections::BTreeSet;
use suwop_catalog::{
    Catalog, CommitError, ScanEnd, StoreError, Upsert, fences::FenceKind, fixture::UnknownCommit,
    journal::JournalRecord,
};
use suwop_core::{
    app::SavedLibrary,
    apple_visibility::VisibilityOutcome,
    domain::{ScanAccess, TransferPhase, TransferReceipt},
    immich::UploadPhase,
    immich_visibility::ImmichVisibility,
    journal_records::content_access,
    synthetic,
};
type Test = Result<(), Box<dyn std::error::Error>>;

fn load(c: &Catalog, s: &SavedLibrary) -> Test {
    c.write(|tx| {
        tx.set_apple_gate(true)?;
        for snapshot in &s.snapshots {
            let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
            tx.upsert_assets(scope, &snapshot.assets, Upsert::Verified)?;
        }
        Ok(())
    })?;
    Ok(())
}
fn stage<R: JournalRecord>(c: &Catalog, r: &R, rev: Option<i64>, faults: bool) -> Test {
    if faults {
        c.fail_commit(1, CommitError::Rejected(StoreError::Storage))?;
        assert_eq!(
            c.persist_stage(r, rev).err(),
            Some(CommitError::Rejected(StoreError::Storage))
        );
        c.unknown_commit(UnknownCommit::Missing)?;
        assert_eq!(
            c.persist_stage(r, rev).err(),
            Some(CommitError::Rejected(StoreError::Stale))
        );
        c.unknown_commit(UnknownCommit::Landed)?;
    }
    c.persist_stage(r, rev)?.authorize(r)?;
    assert!(c.persist_stage(r, rev).is_err());
    Ok(())
}
fn receipt(c: &Catalog, r: &TransferReceipt, rev: Option<i64>, faults: bool) -> Test {
    if faults {
        c.fail_commit(1, CommitError::Rejected(StoreError::Storage))?;
        assert_eq!(
            c.persist_receipt(r, rev).err(),
            Some(CommitError::Rejected(StoreError::Storage))
        );
        c.unknown_commit(UnknownCommit::Missing)?;
        assert_eq!(
            c.persist_receipt(r, rev).err(),
            Some(CommitError::Rejected(StoreError::Stale))
        );
        c.unknown_commit(UnknownCommit::Landed)?;
    }
    c.persist_receipt(r, rev)?.authorize_receipt(r)?;
    assert!(c.persist_receipt(r, rev).is_err());
    Ok(())
}
fn stages(c: &Catalog, s: &SavedLibrary, faults: bool) -> Test {
    let mut r = s.receipts[0].clone();
    let destination = std::mem::take(&mut r.destination);
    receipt(c, &r, None, faults)?;
    r.destination = destination;
    r.phase = TransferPhase::Copied;
    c.write(|tx| tx.put_receipt(&r, Some(1)))?;
    r.phase = TransferPhase::DeletingSource;
    receipt(c, &r, Some(2), faults)?;
    let import = &s.external_imports[0];
    c.write(|tx| tx.put_journal(import, None))?;
    stage(c, &import.prepare_submission()?, Some(1), faults)?;
    stage(c, &s.metadata_operations[0], None, faults)?;
    stage(c, &s.amazon_uploads[0], None, faults)?;
    stage(c, &s.upload_intents[0], None, faults)?;
    let intent = &s.upload_intents[0];
    let mut pending = intent.pending(s.pending_uploads[0].key.asset_id.clone());
    c.persist_promotion(intent, 1, &pending)?;
    pending.phase = UploadPhase::MetadataStarted;
    stage(c, &pending, Some(1), faults)?;
    let mut another = intent.clone();
    another.token = "unsettled".into();
    stage(c, &another, None, faults)?;
    if !faults {
        let mut upload = s.amazon_uploads[0].clone();
        upload.node_id = Some("created".into());
        c.persist_result(&upload, Some(1))?;
        upload.verified = true;
        c.persist_result(&upload, Some(2))?;
        c.persist_removal::<suwop_core::immich::PendingUpload>(&pending.id(), 2)?;
        c.persist_removal::<suwop_core::immich::UploadIntent>(&another.token, 1)?;
        let mut refused = s.amazon_uploads[0].clone();
        refused.receipt_id = "refused".into();
        c.persist_stage(&refused, None)?.authorize(&refused)?;
        c.persist_removal::<suwop_core::amazon::UploadRecord>(&refused.id(), 1)?;
    }
    stage(c, &s.pending_edit_pastes[0], None, faults)?;
    stage(c, &s.protected_entries[0], None, faults)?;
    stage(c, &s.pending_trash[0], None, faults)?;
    stage(c, &s.pending_apple_trash[0], None, faults)?;
    stage(c, &s.apple_visibility_operations[0], None, faults)?;
    let mut visibility = s.immich_visibility_operations[0].clone();
    visibility.outcome = VisibilityOutcome::Unknown;
    visibility.observation = None;
    stage(c, &visibility, None, faults)?;
    stage(c, &s.immich_live_operations[0], None, faults)?;
    Ok(())
}
#[test]
fn all_native_stages_require_acknowledgment_and_recovery_never_reissues() -> Test {
    let c = Catalog::open_temp()?;
    let s = synthetic::generate(246, 20);
    load(&c, &s)?;
    stages(&c, &s, true)?;
    assert_eq!(
        c.read(|tx| Ok((tx.active_count()?, tx.recovered_count()?)))?,
        (12, 0)
    );
    c.recover_open()?;
    c.recover_open()?;
    let r = c
        .read(|tx| tx.receipt(&s.receipts[0].id))?
        .ok_or("receipt")?;
    assert_eq!(r.value.phase, TransferPhase::DeletionUncertain);
    assert_eq!(r.rev, 4);
    assert_eq!(
        c.read(|tx| Ok(tx.active_count()? + tx.recovered_count()?))?,
        11
    );
    let mut retry = r.value;
    retry.phase = TransferPhase::DeletingSource;
    assert!(c.persist_receipt(&retry, Some(r.rev)).is_err());
    assert!(c.read(|tx| Ok(tx.integrity_check()? && tx.recovered_stages()?))?);
    let import = c
        .read(|tx| {
            tx.journal::<suwop_core::external_import::ImportJournal>(&s.external_imports[0].id)
        })?
        .ok_or("import")?;
    assert_eq!(
        import.value.phase,
        suwop_core::external_import::ImportPhase::Uncertain
    );
    assert!(c.persist_stage(&s.metadata_operations[0], Some(2)).is_err());
    Ok(())
}
fn foreign<R: JournalRecord>(c: &Catalog, r: &R, rev: Option<i64>) -> Test {
    c.unknown_commit(UnknownCommit::OtherAttempt)?;
    assert_eq!(
        c.persist_stage(r, rev).err(),
        Some(CommitError::Rejected(StoreError::Stale))
    );
    assert_eq!(
        c.read(|tx| tx.journal::<R>(&r.id()))?.ok_or("missing")?.rev,
        rev.unwrap_or_default() + 1
    );
    Ok(())
}
#[test]
fn foreign_attempts_with_the_right_revision_and_phase_never_authorize() -> Test {
    let c = Catalog::open_temp()?;
    let s = synthetic::generate(246, 20);
    load(&c, &s)?;
    let mut r = s.receipts[0].clone();
    let destination = std::mem::take(&mut r.destination);
    c.unknown_commit(UnknownCommit::OtherAttempt)?;
    assert_eq!(
        c.persist_receipt(&r, None).err(),
        Some(CommitError::Rejected(StoreError::Stale))
    );
    r.destination = destination;
    r.phase = TransferPhase::Copied;
    c.write(|tx| tx.put_receipt(&r, Some(1)))?;
    r.phase = TransferPhase::DeletingSource;
    c.unknown_commit(UnknownCommit::OtherAttempt)?;
    assert_eq!(
        c.persist_receipt(&r, Some(2)).err(),
        Some(CommitError::Rejected(StoreError::Stale))
    );
    c.write(|tx| tx.put_journal(&s.external_imports[0], None))?;
    foreign(&c, &s.external_imports[0].prepare_submission()?, Some(1))?;
    foreign(&c, &s.metadata_operations[0], None)?;
    foreign(&c, &s.amazon_uploads[0], None)?;
    foreign(&c, &s.upload_intents[0], None)?;
    let mut pending = s.pending_uploads[0].clone();
    c.write(|tx| tx.put_journal(&pending, None))?;
    pending.phase = UploadPhase::MetadataStarted;
    foreign(&c, &pending, Some(1))?;
    foreign(&c, &s.pending_edit_pastes[0], None)?;
    foreign(&c, &s.protected_entries[0], None)?;
    foreign(&c, &s.pending_trash[0], None)?;
    foreign(&c, &s.pending_apple_trash[0], None)?;
    foreign(&c, &s.apple_visibility_operations[0], None)?;
    let mut visibility = s.immich_visibility_operations[0].clone();
    visibility.outcome = VisibilityOutcome::Unknown;
    foreign(&c, &visibility, None)?;
    foreign(&c, &s.immich_live_operations[0], None)
}
#[test]
fn content_access_matches_one_thousand_libraries() -> Test {
    for seed in 0..1000 {
        let mut s = synthetic::generate(seed, 20);
        let full = seed % 2 == 0;
        s.snapshots[1].access = if full {
            ScanAccess::Full
        } else {
            ScanAccess::Limited
        };
        if seed % 4 < 2 {
            s.immich_live_operations.clear();
        }
        let op = &mut s.immich_visibility_operations[0];
        if seed % 5 != 0 {
            op.observation = Some(ImmichVisibility::Archive);
        }
        if seed % 7 == 0 {
            op.witness_digest = "0".repeat(64);
        }
        if seed % 11 == 0 {
            let mut other = op.clone();
            other.id = "cccccccc-0000-4000-8000-000000000000".into();
            other.witness_digest = "f".repeat(64);
            s.immich_visibility_operations.push(other);
        }
        let apple = &mut s.snapshots[0].assets;
        if seed % 3 == 0 {
            apple.push(apple[1].clone());
        }
        if seed % 5 == 0 {
            apple[2].apple_visibility = suwop_core::domain::AppleVisibility::Hidden;
        }
        s.metadata_intent_holds.push(apple[4].key.clone());
        let grants: BTreeSet<_> = s
            .snapshots
            .iter()
            .flat_map(|v| &v.assets)
            .enumerate()
            .filter(|(i, _)| (i + usize::try_from(seed).unwrap_or_default()) % 3 == 0)
            .map(|(_, a)| a.key.clone())
            .collect();
        let c = Catalog::open_temp()?;
        c.write(|tx| {
            for snapshot in &s.snapshots {
                let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
                let scan = tx.begin_scan(scope)?;
                tx.scan_batch(scan, &snapshot.assets, &[])?;
                tx.finish_scan(
                    scan,
                    &ScanEnd::Full {
                        access: snapshot.access,
                        scanned_at: 1.,
                        token: None,
                    },
                )?;
            }
            for b in &s.immich_live_operations {
                tx.put_journal(b, None)?;
            }
            for v in &s.immich_visibility_operations {
                tx.put_journal(v, None)?;
            }
            tx.put_journal(&s.apple_visibility_operations[0], None)?;
            tx.put_journal(&s.protected_entries[0], None)?;
            tx.set_fences(
                "hold",
                FenceKind::MetadataIntentHold,
                &s.metadata_intent_holds,
            )?;
            for k in &grants {
                tx.grant_presentation(tx.read().asset_pk(k)?, true)?;
            }
            Ok(())
        })?;
        let expected = content_access(&s, &grants);
        c.read(|tx| {
            for (key, operate, present) in expected {
                assert_eq!(
                    (tx.can_operate(&key, true)?, tx.can_present(&key, true)?),
                    (operate, present),
                    "seed {seed}"
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "macOS process crash loop"]
fn sigkill_recovery() -> Test {
    use std::{fs, os::unix::process::ExitStatusExt, process::Command, time::Duration};
    const ROOT: &str = "SUWOP_STAGE_CRASH_ROOT";
    if let Some(dir) = std::env::var_os(ROOT) {
        let root = std::path::PathBuf::from(dir);
        for cycle in 0.. {
            let s = synthetic::generate(cycle, 20);
            let c = Catalog::open(&root.join(cycle.to_string()))?;
            load(&c, &s)?;
            if cycle == 1 {
                fs::write(root.join("ready"), [])?;
            }
            stages(&c, &s, false)?;
        }
        return Ok(());
    }
    let mut random = 246_u64;
    for point in 0..200 {
        let root = std::env::temp_dir().join(format!("suwop-crash-{}-{point}", std::process::id()));
        fs::create_dir(&root)?;
        let mut child = Command::new(std::env::current_exe()?)
            .args(["--ignored", "--exact", "catalog_fences::sigkill_recovery"])
            .env(ROOT, &root)
            .stdout(std::process::Stdio::null())
            .spawn()?;
        while !root.join("ready").exists() {
            if child.try_wait()?.is_some() {
                return Err("writer failed".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        std::thread::sleep(Duration::from_micros((random >> 32) % 14_000));
        child.kill()?;
        assert_eq!(child.wait()?.signal(), Some(9));
        for entry in fs::read_dir(&root)? {
            let dir = entry?.path();
            if dir.is_dir() {
                let c = Catalog::open(&dir)?;

                assert!(c.read(|tx| Ok(tx.integrity_check()? && tx.recovered_stages()?))?);
            }
        }
        fs::remove_dir_all(root)?;
    }
    Ok(())
}
fn rejected<T>(result: Result<T, CommitError>) {
    assert!(matches!(result.err(), Some(CommitError::Rejected(_))));
}
#[test]
fn invalid_records_namespace_collisions_and_illegal_transitions_roll_back() -> Test {
    let c = Catalog::open_temp()?;
    let s = synthetic::generate(246, 20);
    load(&c, &s)?;
    let mut invalid = s.clone();
    invalid.immich_connections.clear();
    rejected(c.write(|tx| tx.put_connections(&invalid)));
    c.write(|tx| tx.put_connections(&s))?;
    assert_eq!(
        c.read(|tx| Ok(tx.connections::<SavedLibrary>()?.immich_connections.len()))?,
        1
    );
    let mut import = s.external_imports[0].clone();
    import.item.resources.clear();
    rejected(c.write(|tx| tx.put_journal(&import, None)));
    let mut import = s.external_imports[0].clone();
    rejected(c.write(|tx| {
        tx.put_journal(
            &import
                .prepare_submission()
                .map_err(|_| StoreError::Invalid)?,
            None,
        )
    }));
    c.write(|tx| tx.put_journal(&import, None))?;
    import.destination_scope = "other".into();
    rejected(c.write(|tx| tx.put_journal(&import, Some(1))));
    let mut metadata = s.metadata_operations[0].clone();
    metadata.id = import.id.clone();
    rejected(c.write(|tx| tx.put_journal(&metadata, None)));
    let mut metadata = s.metadata_operations[0].clone();
    metadata.before.clear();
    rejected(c.write(|tx| tx.put_journal(&metadata, None)));
    let mut metadata = s.metadata_operations[0].clone();
    c.write(|tx| tx.put_journal(&metadata, None))?;
    metadata.edit = suwop_core::metadata::MetadataEdit::RemoveLocation;
    rejected(c.write(|tx| tx.put_journal(&metadata, Some(1))));
    metadata = s.metadata_operations[0].clone();
    metadata.outcome = suwop_core::metadata::MetadataOutcome::NotApplied;
    c.write(|tx| tx.put_journal(&metadata, Some(1)))?;
    let mut apple = s.apple_visibility_operations[0].clone();
    apple.targets.clear();
    rejected(c.write(|tx| tx.put_journal(&apple, None)));
    let mut immich = s.immich_visibility_operations[0].clone();
    immich.witness_digest.clear();
    rejected(c.write(|tx| tx.put_journal(&immich, None)));
    let mut batch = s.immich_live_operations[0].clone();
    batch.intent.digest.clear();
    rejected(c.write(|tx| tx.put_journal(&batch, None)));
    let mut batch = s.immich_live_operations[0].clone();
    batch.steps[0].outcome = suwop_core::immich_live_writes::Outcome::NotStarted;
    rejected(c.write(|tx| tx.put_journal(&batch, None)));
    batch = s.immich_live_operations[0].clone();
    let mut apple = s.apple_visibility_operations[0].clone();
    apple.id = batch.steps[0].id.clone();
    c.write(|tx| tx.put_journal(&batch, None))?;
    rejected(c.write(|tx| tx.put_journal(&apple, None)));
    rejected(
        c.write(|tx| tx.delete_journal::<suwop_core::immich_live_writes::Batch>(&batch.id, 1)),
    );
    c.write(|tx| tx.put_journal(&s.apple_visibility_operations[0], None))?;
    c.write(|tx| tx.put_journal(&s.immich_visibility_operations[0], None))?;
    Ok(())
}
fn accepted(
    mut batch: suwop_core::immich_live_writes::Batch,
) -> suwop_core::immich_live_writes::Batch {
    use suwop_core::immich_live_writes::{Accepted204, Outcome};
    let step = &mut batch.steps[0];
    if let Outcome::Unknown {
        attempt_id,
        accepted,
    } = &mut step.outcome
    {
        *accepted = Some(Accepted204 {
            batch_id: batch.id.clone(),
            step_id: step.id.clone(),
            attempt_id: attempt_id.clone(),
            key: batch.intent.resources[0].initial.key.clone(),
            intent_digest: batch.intent.digest.clone(),
        });
    }
    batch
}
#[test]
fn live_outcomes_need_an_open_cursor_and_their_own_commit() -> Test {
    use suwop_core::immich_live_writes::{self as live, Outcome};
    let c = Catalog::open_temp()?;
    let s = synthetic::generate(246, 20);
    let batch = &s.immich_live_operations[0];
    let closure = &s.immich_live_unstarted_closures[0];
    let legacy = &s.immich_live_legacy_reconciliations[0];
    rejected(c.write(|tx| tx.put_journal(closure, None)));
    rejected(c.write(|tx| tx.put_journal(legacy, None)));
    c.write(|tx| tx.put_journal(&s.immich_visibility_operations[0], None))?;
    c.write(|tx| tx.put_journal(batch, None))?;
    let next = accepted(batch.clone());
    let mut changed = batch.clone();
    changed.steps[0].outcome = Outcome::NotStarted;
    rejected(c.write(|tx| tx.put_journal(&changed, Some(1))));
    let mut other: live::Batch = serde_json::from_str(
        &serde_json::to_string(batch)?.replace("00000000-0000-4000-", "10000000-0000-4000-"),
    )?;
    other.intent.digest = live::intent_digest(&other.intent)?;
    rejected(c.write(|tx| {
        tx.put_journal(&next, Some(1))?;
        tx.put_journal(&other, None)
    }));
    rejected(c.write(|tx| {
        tx.put_journal(legacy, None)?;
        tx.put_journal(&next, Some(1))
    }));
    rejected(c.write(|tx| {
        tx.put_journal(closure, None)?;
        tx.put_journal(&next, Some(1))
    }));
    c.write(|tx| tx.put_journal(&other, None))?;
    let second = accepted(other);
    rejected(c.write(|tx| {
        tx.put_journal(&next, Some(1))?;
        tx.put_journal(&second, Some(1))
    }));
    c.write(|tx| tx.put_journal(&second, Some(1)))?;
    c.write(|tx| tx.put_journal(closure, None))?;
    rejected(c.write(|tx| tx.put_journal(&next, Some(1))));
    let mut duplicate = closure.clone();
    duplicate.id = "eeeeeeee-0000-4000-8000-000000000000".into();
    duplicate.digest = live::closure_digest(&duplicate)?;
    rejected(c.write(|tx| tx.put_journal(&duplicate, None)));
    rejected(c.write(|tx| tx.put_journal(closure, Some(1))));
    c.write(|tx| tx.put_journal(legacy, None))?;
    rejected(c.write(|tx| tx.put_journal(legacy, Some(1))));
    Ok(())
}

fn result_faults(
    c: &Catalog,
    mut write: impl FnMut() -> Result<i64, CommitError>,
    foreign: bool,
) -> Test {
    c.fail_commit(1, CommitError::Rejected(StoreError::Storage))?;
    assert_eq!(write(), Err(CommitError::Rejected(StoreError::Storage)));
    c.unknown_commit(UnknownCommit::Missing)?;
    assert_eq!(write(), Err(CommitError::Rejected(StoreError::Stale)));
    c.unknown_commit(if foreign {
        UnknownCommit::OtherAttempt
    } else {
        UnknownCommit::Landed
    })?;
    let result = write();
    if foreign {
        assert_eq!(result, Err(CommitError::Rejected(StoreError::Stale)));
    } else {
        result?;
    }
    Ok(())
}
#[test]
fn promotion_results_and_tombstones_settle_by_attempt() -> Test {
    use suwop_core::{
        amazon::UploadRecord,
        immich::{PendingUpload, UploadIntent},
    };
    for foreign in [false, true] {
        let c = Catalog::open_temp()?;
        let s = synthetic::generate(246, 20);
        let mut amazon = s.amazon_uploads[0].clone();
        c.persist_stage(&amazon, None)?.authorize(&amazon)?;
        amazon.node_id = Some("node".into());
        result_faults(&c, || c.persist_result(&amazon, Some(1)), foreign)?;
        amazon.verified = true;
        result_faults(&c, || c.persist_result(&amazon, Some(2)), foreign)?;
        let mut refused = s.amazon_uploads[0].clone();
        refused.receipt_id = "refused".into();
        c.persist_stage(&refused, None)?.authorize(&refused)?;
        result_faults(
            &c,
            || c.persist_removal::<UploadRecord>(&refused.id(), 1),
            foreign,
        )?;
        let mut intent = s.upload_intents[0].clone();
        c.persist_stage(&intent, None)?.authorize(&intent)?;
        result_faults(
            &c,
            || c.persist_removal::<UploadIntent>(&intent.token, 1),
            foreign,
        )?;
        intent.token = "next".into();
        c.persist_stage(&intent, None)?.authorize(&intent)?;
        let mut pending = s.pending_uploads[0].clone();
        pending.source = intent.source.clone();
        pending.resource = intent.resource.clone();
        pending.signature = intent.signature.clone();
        result_faults(&c, || c.persist_promotion(&intent, 1, &pending), foreign)?;
        assert!(
            c.read(|tx| tx.journal::<UploadIntent>(&intent.token))?
                .is_none()
        );
        result_faults(
            &c,
            || c.persist_removal::<PendingUpload>(&pending.id(), 1),
            foreign,
        )?;
        assert!(
            c.read(|tx| tx.journal::<PendingUpload>(&pending.id()))?
                .is_none()
        );
        assert_eq!(c.persist_result(&pending, None)?, 3);
        rejected(c.persist_removal::<PendingUpload>(&pending.id(), 1));
    }
    Ok(())
}
#[test]
fn visibility_is_rechecked_on_replacement_access_loss_and_open() -> Test {
    let c = Catalog::open_temp()?;
    let s = synthetic::generate(246, 20);
    load(&c, &s)?;
    let mut record = s.immich_visibility_operations[0].clone();
    record.observation = Some(ImmichVisibility::Archive);
    let mut a = s.snapshots[1].assets[0].clone();
    let allowed = || c.read(|tx| tx.can_operate(&record.key, true));
    c.write(|tx| tx.put_journal(&record, None))?;
    assert!(!allowed()?);
    let scope = c
        .write(|tx| {
            let id = tx.scope(a.key.provider, &a.key.scope)?;
            tx.set_full_access(id, true)?;
            Ok(id)
        })?
        .value;
    assert!(allowed()?);
    let sha = a.resources[0].sha1.take();
    c.write(|tx| tx.upsert_assets(scope, std::slice::from_ref(&a), Upsert::Verified))?;
    assert!(!allowed()?);
    a.resources[0].sha1 = sha;
    c.write(|tx| tx.upsert_assets(scope, std::slice::from_ref(&a), Upsert::Verified))?;
    assert!(allowed()?);
    c.write(|tx| tx.set_full_access(scope, false))?;
    assert!(!allowed()?);
    c.write(|tx| tx.set_full_access(scope, true))?;
    assert!(allowed()?);
    c.recover_open()?;
    assert!(!allowed()?);
    Ok(())
}

#[test]
fn source_uncertainty_blocks_another_move_and_copy_cannot_delete() -> Test {
    use suwop_core::domain::TransferIntent;
    let s = synthetic::generate(246, 20);
    let c = Catalog::open_temp()?;
    load(&c, &s)?;
    let mut rows = vec![];
    for (i, intent) in [
        TransferIntent::Copy,
        TransferIntent::Move,
        TransferIntent::Move,
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = s.receipts[0].clone();
        r.id = i.to_string();
        r.intent = intent;
        let destination = std::mem::take(&mut r.destination);
        let stage = c.persist_receipt(&r, None)?;
        let mut other = r.clone();
        other.destination_scope = "other".into();
        assert!(stage.authorize_receipt(&other).is_err());
        r.destination = destination;
        r.phase = TransferPhase::Copied;
        c.write(|tx| tx.put_receipt(&r, Some(1)))?;
        r.phase = TransferPhase::DeletingSource;
        rows.push(r);
    }
    rejected(c.persist_receipt(&rows[0], Some(2)));
    let mut trash = s.pending_trash[0].clone();
    trash.assets[0].checksum = rows[1].source[0].resources[0]
        .sha1
        .clone()
        .ok_or("checksum")?;
    c.persist_stage(&trash, None)?.authorize(&trash)?;
    rejected(c.persist_receipt(&rows[1], Some(2)));
    c.persist_removal::<suwop_core::trash::TrashOperation>(&trash.id, 1)?;
    c.persist_receipt(&rows[1], Some(2))?
        .authorize_receipt(&rows[1])?;
    rejected(c.persist_receipt(&rows[2], Some(2)));
    c.recover_open()?;
    c.write(|tx| tx.set_apple_gate(true))?;
    rejected(c.persist_receipt(&rows[2], Some(2)));
    assert_eq!(
        c.read(|tx| tx.receipts_touching(&[rows[1].source[0].key.clone()]))?
            .len(),
        3
    );
    Ok(())
}

#[test]
fn superseding_requires_an_exact_unclaimed_step_without_an_unknown_sibling() -> Test {
    use suwop_core::immich_live_writes::{self as live, NoSubmissionRecord, Outcome};
    let c = Catalog::open_temp()?;
    let s = synthetic::generate(246, 20);
    let mut old = s.immich_live_operations[0].clone();
    c.persist_stage(&old, None)?.authorize(&old)?;
    let mut successor: live::Batch = serde_json::from_str(
        &serde_json::to_string(&old)?.replace("00000000-0000-4000-", "10000000-0000-4000-"),
    )?;
    let mut reference = s.immich_live_unstarted_closures[0].references[0].clone();
    successor.intent.resources[0].initial = old.intent.resources[0].initial.clone();
    successor.intent.resources[1].initial = old.intent.resources[1].initial.clone();
    successor.intent.owner_id.clone_from(&old.intent.owner_id);
    successor.intent.selections[0].parent = old.intent.selections[0].parent.clone();
    successor.intent.supersedes = vec![reference.clone()];
    successor.intent.digest = live::intent_digest(&successor.intent)?;
    rejected(c.write(|tx| tx.put_journal(&successor, None)));
    let Outcome::Unknown { attempt_id, .. } = old.steps[0].outcome.clone() else {
        return Err("attempt".into());
    };
    old.steps[0].outcome = Outcome::NotApplied {
        attempt_id: attempt_id.clone(),
        no_submission: NoSubmissionRecord {
            batch_id: old.id.clone(),
            step_id: old.steps[0].id.clone(),
            attempt_id,
            key: old.intent.resources[0].initial.key.clone(),
            intent_digest: old.intent.digest.clone(),
        },
    };
    c.write(|tx| tx.put_journal(&old, Some(1)))?;
    rejected(c.write(|tx| tx.put_journal(&successor, None)));
    reference.retired_outcomes_digest = live::retired_outcomes_digest(&old)?;
    successor.intent.supersedes = vec![reference.clone()];
    successor.intent.digest = live::intent_digest(&successor.intent)?;
    c.persist_stage(&successor, None)?.authorize(&successor)?;
    let mut closure = s.immich_live_unstarted_closures[0].clone();
    closure.references = vec![reference];
    closure.digest = live::closure_digest(&closure)?;
    rejected(c.write(|tx| tx.put_journal(&closure, None)));
    Ok(())
}

#[test]
fn reopening_after_each_copy_and_move_commit_never_renews_deletion_authority() -> Test {
    use TransferPhase::{Copied, Copying, DeletingSource, DeletionUncertain, Moved};
    use suwop_core::domain::TransferIntent;
    let data = synthetic::generate(246, 20);
    for (intent, phases) in [
        (TransferIntent::Copy, &[Copying, Copied][..]),
        (
            TransferIntent::Move,
            &[Copying, Copied, DeletingSource, Moved][..],
        ),
    ] {
        for stop in 0..phases.len() {
            const CRASH: &str = "SUWOP_RECEIPT_CRASH";
            const ROOT: &str = "SUWOP_RECEIPT_ROOT";
            let point = format!("{intent:?}-{stop}");
            if let Ok(target) = std::env::var(CRASH) {
                if target != point {
                    continue;
                }
                let root =
                    std::path::PathBuf::from(std::env::var_os(ROOT).ok_or("missing crash root")?);
                let c = Catalog::open(&root)?;
                load(&c, &data)?;
                let mut r = data.receipts[0].clone();
                r.intent = intent;
                let destination = std::mem::take(&mut r.destination);
                let mut rev = None;
                for &phase in &phases[..=stop] {
                    r.phase = phase;
                    if phase == Copied {
                        r.destination.clone_from(&destination);
                    }
                    rev = Some(if matches!(phase, Copying | DeletingSource) {
                        let stage = c.persist_receipt(&r, rev)?;
                        let version = stage.revision();
                        stage.authorize_receipt(&r)?;
                        version
                    } else {
                        c.write(|tx| tx.put_receipt(&r, rev))?.value
                    });
                }
                std::process::exit(86);
            }
            let root =
                std::env::temp_dir().join(format!("suwop-reopen-{}-{point}", std::process::id()));
            std::fs::create_dir(&root)?;
            let status=std::process::Command::new(std::env::current_exe()?)
                .args(["--exact","catalog_fences::reopening_after_each_copy_and_move_commit_never_renews_deletion_authority"])
                .env(CRASH,point)
                .env(ROOT,&root)
                .status()?;
            assert_eq!(status.code(), Some(86));
            let r = &data.receipts[0];
            let reopened = Catalog::open(&root)?;
            let row = reopened
                .read(|tx| tx.receipt(&r.id))?
                .ok_or("missing receipt")?;
            let expected = if phases[stop] == DeletingSource {
                DeletionUncertain
            } else {
                phases[stop]
            };
            assert_eq!(row.value.phase, expected);
            if intent == TransferIntent::Copy || expected != Copied {
                reopened.write(|tx| tx.set_apple_gate(true))?;
                let mut retry = row.value;
                retry.phase = DeletingSource;
                rejected(reopened.persist_receipt(&retry, Some(row.rev)));
            }
            drop(reopened);
            std::fs::remove_dir_all(root)?;
        }
    }
    Ok(())
}

#[test]
fn every_journal_stage_is_recovered_after_reopen() -> Test {
    fn recovered<R: JournalRecord>(c: &Catalog, expected: &R) -> Test {
        let row = c
            .read(|tx| tx.journal::<R>(&expected.id()))?
            .ok_or("missing stage")?;
        assert_eq!(
            serde_json::to_value(row.value)?,
            serde_json::to_value(expected)?
        );
        assert!(c.read(|tx| Ok(tx.journal_in_flight::<R>()?.is_empty()))?);
        Ok(())
    }
    let root = std::env::temp_dir().join(format!("suwop-journals-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    let s = synthetic::generate(246, 20);
    {
        let c = Catalog::open(&root)?;
        load(&c, &s)?;
        stages(&c, &s, true)?;
        c.persist_result(&s.immich_live_unstarted_closures[0], None)?;
    }
    let c = Catalog::open(&root)?;
    recovered(&c, &s.external_imports[0].prepare_submission()?.recover())?;
    recovered(&c, &s.metadata_operations[0])?;
    recovered(&c, &s.amazon_uploads[0])?;
    recovered(&c, &s.immich_live_operations[0])?;
    recovered(&c, &s.immich_live_unstarted_closures[0])?;
    recovered(&c, &s.protected_entries[0])?;
    recovered(&c, &s.apple_visibility_operations[0])?;
    recovered(&c, &s.pending_edit_pastes[0])?;
    let mut visibility = s.immich_visibility_operations[0].clone();
    visibility.outcome = VisibilityOutcome::Unknown;
    visibility.observation = None;
    recovered(&c, &visibility)?;
    let mut intent = s.upload_intents[0].clone();
    let mut pending = intent.pending(s.pending_uploads[0].key.asset_id.clone());
    pending.phase = UploadPhase::MetadataStarted;
    recovered(&c, &pending)?;
    intent.token = "unsettled".into();
    recovered(&c, &intent)?;
    drop(c);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn batch_stages_and_removals_settle_every_attempt_or_none() -> Test {
    use suwop_catalog::{
        journal::JournalFamily,
        stage::JournalChange::{Remove, Stage},
    };
    let s = synthetic::generate(246, 20);
    let first = &s.protected_entries[0];
    let mut second = first.clone();
    second.id.push_str("-second");
    second.key.asset_id.push_str("-second");
    for fault in [
        UnknownCommit::Missing,
        UnknownCommit::OtherAttempt,
        UnknownCommit::Landed,
    ] {
        let c = Catalog::open_temp()?;
        let expected = match fault {
            UnknownCommit::Missing => 0,
            _ => 2,
        };
        let landed = matches!(fault, UnknownCommit::Landed);
        c.unknown_commit(fault)?;
        let result = c.persist_batch(&[Stage(first, None), Stage(&second, None)]);
        assert_eq!(
            c.read(|tx| tx.history_count(JournalFamily::Protection))?,
            expected
        );
        if !landed {
            rejected(result);
            continue;
        }
        let stages = result?;
        assert_eq!(stages.len(), 2);
        let rev = stages[0].revision();
        let other = stages[1].revision();
        for (stage, row) in stages.into_iter().zip([first, &second]) {
            stage.authorize(row)?;
        }
        rejected(c.persist_batch(&[Remove(first, rev), Remove(&second, other + 1)]));
        assert_eq!(c.read(|tx| tx.history_count(JournalFamily::Protection))?, 2);
        c.unknown_commit(UnknownCommit::Missing)?;
        rejected(c.persist_batch(&[Remove(first, rev), Remove(&second, other)]));
        assert_eq!(c.read(|tx| tx.history_count(JournalFamily::Protection))?, 2);
        c.unknown_commit(UnknownCommit::Landed)?;
        c.persist_batch(&[Remove(first, rev), Remove(&second, other)])?;
        assert_eq!(c.read(|tx| tx.history_count(JournalFamily::Protection))?, 0);
    }
    Ok(())
}
