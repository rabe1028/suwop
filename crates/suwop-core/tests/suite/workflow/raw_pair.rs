use super::*;
use suwop_core::immich::{HttpRequest, OrdinaryContentPurpose};

const RAW: &str = "55555555-5555-4555-8555-555555555555";
const STACK: &str = "66666666-6666-4666-8666-666666666666";

#[derive(Default, PartialEq)]
enum Fault {
    #[default]
    None,
    Conflict,
    Lost,
    ReadbackFailed,
    UpdateTime,
    ChangeBytes,
    Enrich,
}
#[derive(Default, PartialEq)]
enum Kind {
    #[default]
    Raw,
    Live,
}

#[derive(Default)]
pub(super) struct Pair {
    stacks: usize,
    stacked: bool,
    fault: Fault,
    pub(super) raw: bool,
    downloads: usize,
    published: bool,
    kind: Kind,
}

impl Shell {
    fn raw_pair() -> Self {
        let mut shell = Self::new();
        shell.pair = Some(Pair::default());
        let mut file = shell.source.files[0].clone();
        file.resource.id = "1".into();
        file.resource.name = "test.dng".into();
        file.resource.role = ResourceRole::RawImage;
        file.resource.sha1 = Some("2".repeat(40));
        file.path = "/tmp/test.dng".into();
        file.signature.sha256 = "c".repeat(64);
        shell.source.assets[0].resources.push(file.resource.clone());
        shell.source.files.push(file);
        shell
    }

    pub(super) fn pair_http(&mut self, req: HttpRequest) -> Result<Value, String> {
        let raw = req.url.contains(RAW);
        let file = &self.source.files[usize::from(raw)];
        let pair = self.pair.as_mut().ok_or("missing pair")?;
        let live = pair.kind == Kind::Live;
        let body = if req.method == "POST" && req.url.ends_with("/assets") {
            let mut reply = self.upload_response(&req)?;
            if matches!(self.uploaded_name.as_str(), "test.dng" | "test.mov") {
                reply["id"] = json!(RAW);
            }
            reply
        } else if req.method == "POST" && req.url.ends_with("/stacks") {
            assert_eq!(req.body, Some(json!({"assetIds":[ID,RAW]})));
            pair.stacks += 1;
            pair.stacked = true;
            if pair.fault == Fault::Lost {
                return Err("stack reply lost".into());
            }
            json!({"id":STACK})
        } else if req.method == "PUT" {
            self.metadata_writes += 1;
            Value::Null
        } else {
            let auth = req
                .ordinary_content_authorization
                .as_ref()
                .ok_or("missing read authority")?;
            if !pair.published
                && !matches!(auth.purpose, OrdinaryContentPurpose::DestinationReadback)
            {
                return Err("unpublished destination used ordinary Read".into());
            }
            assert_ne!(auth.expected_revision, "");
            assert!(
                auth.source_keys
                    .iter()
                    .any(|k| k.asset_id == if raw && !live { RAW } else { ID }
                        || (live && raw && k.asset_id == RAW))
            );
            if req.download_path.is_some() {
                pair.downloads += 1;
                Value::Null
            } else if req.url.contains("asset-files") {
                json!([])
            } else {
                let stack = if pair.stacked && pair.fault != Fault::ReadbackFailed {
                    json!({"id":STACK,"primaryAssetId":ID,"assetCount":2})
                } else if pair.fault == Fault::Conflict && raw {
                    json!({"id":STACK,"primaryAssetId":RAW,"assetCount":3})
                } else {
                    Value::Null
                };
                let update = pair.fault == Fault::UpdateTime && pair.downloads >= 1;
                let changed = pair.fault == Fault::ChangeBytes && pair.downloads >= 1;
                let enrich = pair.fault == Fault::Enrich && pair.downloads >= 1;
                let mut body = self.remote_asset();
                body["visibility"] = json!("timeline");
                if live && raw {
                    body["type"] = json!("VIDEO");
                } else if live {
                    body["livePhotoVideoId"] = json!(RAW);
                }
                if enrich {
                    body["updatedAt"] = json!("1970-01-01T00:00:12Z");
                    body["exifInfo"]["timeZone"] = json!("Asia/Tokyo");
                }
                if update {
                    body["updatedAt"] = json!("1970-01-01T00:00:12Z");
                }
                body["id"] = json!(if raw { RAW } else { ID });
                body["originalFileName"] = json!(file.resource.name);
                body["checksum"] = if changed {
                    json!("3".repeat(40))
                } else {
                    json!(file.resource.sha1)
                };
                body["stack"] = stack;
                body
            }
        };
        self.pair.as_mut().ok_or("pair")?.raw = raw;
        serde_json::to_value(HttpResponse {
            status: 200,
            body,
            path: req.download_path,
        })
        .map_err(|e| e.to_string())
    }
}

fn setup(pair: Pair) -> (TestCore, Shell) {
    let mut shell = Shell::raw_pair();
    if pair.kind == Kind::Live {
        let file = &mut shell.source.files[1];
        file.resource.role = ResourceRole::LiveVideo;
        file.resource.name = "test.mov".into();
        file.path = "/tmp/test.mov".into();
        shell.source.assets[0].resources[1] = file.resource.clone();
    }
    shell.pair = Some(pair);
    let core = core_from_state(CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: shell.source.assets.clone(),
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        }],
        ..CatalogFixture::default()
    });
    (core, shell)
}

#[test]
fn one_copy_reads_both_unpublished_originals_and_creates_one_stack() -> Result<(), String> {
    let (core, mut shell) = setup(Pair::default());
    shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
    assert_eq!(core.view().error, None);
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (2, 2, 0)
    );
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 1);
    let receipt = core.receipt("receipt")?;
    assert_eq!(receipt.phase, TransferPhase::Copied);
    assert_eq!(receipt.destination.len(), 2);
    assert!(receipt.destination.iter().all(|a| {
        a.immich_stack_membership
            .as_ref()
            .is_some_and(|m| m.id == STACK)
    }));
    Ok(())
}

#[test]
fn never_merge_another_stack_or_accept_unverified_membership() -> Result<(), String> {
    for (pair, posts) in [
        (
            Pair {
                fault: Fault::Conflict,
                ..Pair::default()
            },
            0,
        ),
        (
            Pair {
                fault: Fault::ReadbackFailed,
                ..Pair::default()
            },
            1,
        ),
        (
            Pair {
                fault: Fault::Lost,
                ..Pair::default()
            },
            1,
        ),
    ] {
        let (core, mut shell) = setup(pair);
        shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
        assert!(core.view().error.is_some());
        assert_eq!(shell.pair.as_ref().ok_or("pair")?.stacks, posts);
        assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copying);
        shell.run(&core, move_event())?;
        assert_eq!(shell.deleted, 0);
    }
    Ok(())
}

#[test]
fn already_stacked_pair_needs_no_post() -> Result<(), String> {
    let (core, mut shell) = setup(Pair {
        stacked: true,
        ..Pair::default()
    });
    shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
    assert_eq!(core.view().error, None);
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 0);
    Ok(())
}

#[test]
fn move_rechecks_pair_before_source_deletion() -> Result<(), String> {
    for unstack in [false, true] {
        let (core, mut shell) = setup(Pair::default());
        shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
        assert_eq!(core.view().error, None);
        assert_eq!(shell.deleted, 0);
        let pair = shell.pair.as_mut().ok_or("pair")?;
        pair.published = true;
        pair.stacked = !unstack;
        shell.run(&core, move_event())?;
        assert_eq!(
            shell.deleted,
            usize::from(!unstack),
            "{:?}",
            core.view().error
        );
    }
    Ok(())
}

#[test]
fn history_hides_only_the_exact_interruption_after_success() -> Result<(), String> {
    let (core, mut shell) = setup(Pair {
        fault: Fault::Lost,
        ..Pair::default()
    });
    shell.run(&core, copy_event(&shell, TransferIntent::Move))?;
    assert!(core.view().error.is_some());
    let history = || {
        core.catalog
            .read(|tx| tx.transfer_history(None, 50))
            .map_err(|e| format!("{e:?}"))
    };
    assert_eq!(history()?.len(), 1);
    shell.upload_fault = UploadFault::Duplicate;
    shell.run(&core, copy_with_id(&shell, TransferIntent::Copy, "other"))?;
    assert_eq!(core.view().error, None);
    assert_eq!(history()?.len(), 2);
    shell.run(&core, retry_copy_event(&shell))?;
    assert_eq!(core.view().error, None);
    let page = history()?;
    assert_eq!(page.len(), 2);
    assert!(page.iter().all(|r| r.phase == TransferPhase::Copied));
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copying);
    assert_eq!(shell.pair.as_ref().ok_or("pair")?.stacks, 1);
    Ok(())
}

#[test]
fn readback_allows_a_settled_timestamp_only_but_never_changed_bytes() -> Result<(), String> {
    for fault in [Fault::UpdateTime, Fault::ChangeBytes] {
        let ok = fault == Fault::UpdateTime;
        let (core, mut shell) = setup(Pair {
            fault,
            ..Pair::default()
        });
        shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
        assert_eq!(core.view().error.is_none(), ok, "{:?}", core.view().error);
        assert_eq!(shell.writes, 2);
        assert_eq!(shell.pair.ok_or("pair")?.stacks, usize::from(ok));
    }
    Ok(())
}

#[test]
fn unpublished_live_parent_checks_its_link_without_making_a_raw_stack() -> Result<(), String> {
    let (core, mut shell) = setup(Pair {
        kind: Kind::Live,
        ..Pair::default()
    });
    shell.run(&core, copy_event(&shell, TransferIntent::Copy))?;
    assert_eq!(core.view().error, None);
    assert_eq!(shell.writes, 2);
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 0);
    assert_eq!(core.receipt("receipt")?.phase, TransferPhase::Copied);
    Ok(())
}

use suwop_core::{
    browser::GalleryDestinationKey,
    query::{CopyMode, LibrarySummary, RawGap, RawGapSearch},
    session::SessionSnapshot,
};

fn target() -> GalleryDestinationKey {
    GalleryDestinationKey {
        provider: Provider::Immich,
        scope: "immich".into(),
    }
}
fn copy_session() -> SessionSnapshot {
    SessionSnapshot {
        ready: true,
        apple_ok: true,
        immich: Some(("immich".into(), test_session("immich").version)),
        roster: vec![
            (Provider::Apple, "apple".into(), ScanAccess::Full),
            (Provider::Immich, "immich".into(), ScanAccess::Full),
        ]
        .into(),
        ..Default::default()
    }
}
fn partial() -> (TestCore, Shell) {
    original_copy_fixture(true)
}
fn original_copy_fixture(published: bool) -> (TestCore, Shell) {
    let mut shell = Shell::raw_pair();
    shell.pair = Some(Pair {
        published,
        ..Pair::default()
    });
    let mut jpeg = shell.source.assets[0].clone();
    jpeg.key = AssetKey {
        provider: Provider::Immich,
        scope: "immich".into(),
        asset_id: ID.into(),
    };
    jpeg.resources.truncate(1);
    jpeg.immich_stack = suwop_core::domain::ImmichStackState::Unstacked;
    jpeg.immich_visibility = Some(suwop_repository::model::ImmichVisibility::Timeline);
    let settings = suwop_core::app::ConnectionSettings {
        address: "https://test/api".into(),
        credential_id: "key".into(),
        allow_http: false,
    };
    let core = core_from_state(CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        connection: Some(settings.clone()),
        immich_connections: vec![suwop_core::connections::ImmichConnection {
            scope: "immich".into(),
            settings,
            version: test_session("immich").version,
        }],
        snapshots: vec![
            LibrarySnapshot {
                provider: Provider::Apple,
                scope: "apple".into(),
                assets: shell.source.assets.clone(),
                access: ScanAccess::Full,
                scanned_at: Some(1.0),
            },
            LibrarySnapshot {
                provider: Provider::Immich,
                scope: "immich".into(),
                assets: if published { vec![jpeg] } else { vec![] },
                access: ScanAccess::Full,
                scanned_at: Some(1.0),
            },
        ],
        ..CatalogFixture::default()
    });
    (core, shell)
}
fn find_gaps(core: &TestCore) -> Result<Vec<RawGap>, String> {
    core.catalog
        .read(|tx| {
            RawGapSearch {
                destination: target(),
                search: "test.jpg".into(),
                after: 0,
            }
            .read(tx, &copy_session(), 0)
        })
        .map(|p| p.gaps)
        .map_err(|e| e.to_string())
}
fn repair_event(row: RawGap) -> Event {
    Event::CopyNext {
        keys: vec![row.source.clone()],
        destination: target(),
        repair: Some(row),
        id: "repair".into(),
        now: 100.,
    }
}

#[test]
fn missing_raw_reuses_original_jpeg_and_verifies_stack_once() -> Result<(), String> {
    let (core, mut shell) = partial();
    let gap = find_gaps(&core)?.pop().ok_or("no gap")?;
    assert_eq!(gap.name, "test.dng");
    shell.run(&core, repair_event(gap.clone()))?;
    assert_eq!(core.view().error, None);
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 1, 0)
    );
    assert_eq!(shell.uploaded_name, "test.dng");
    assert_eq!(shell.pair.as_ref().ok_or("pair")?.stacks, 1);
    let receipt = core.receipt("repair")?;
    assert_eq!(receipt.intent, TransferIntent::Copy);
    assert_eq!(receipt.phase, TransferPhase::Copied);
    assert_eq!(find_gaps(&core)?, Vec::<RawGap>::new());
    shell.run(&core, repair_event(gap))?;
    assert_eq!(shell.writes, 1);
    Ok(())
}
#[test]
fn automatic_repair_persists_and_never_replays_an_uncertain_post() -> Result<(), String> {
    let (core, mut shell) = partial();
    shell.run(
        &core,
        Event::SetAutoCopy {
            destination: target(),
            mode: CopyMode::RawGaps,
        },
    )?;
    assert_eq!(core.view().error, None);
    let status = || {
        core.catalog
            .read(|tx| LibrarySummary {}.read(tx, &copy_session(), 0))
            .map_err(|e| e.to_string())?
            .auto_copies
            .pop()
            .ok_or("no status".to_string())
    };
    let key = status()?.next.ok_or("no candidate")?;
    shell.upload_fault = UploadFault::PostLost;
    let run = Event::CopyNext {
        keys: vec![key],
        destination: target(),
        repair: None,
        id: "repair".into(),
        now: 100.,
    };
    shell.run(&core, run.clone())?;
    assert_eq!(shell.writes, 1);
    assert!(status()?.paused);
    shell.run(&core, run)?;
    assert_eq!(shell.writes, 1);
    assert_eq!(shell.deleted, 0);
    Ok(())
}
#[test]
fn new_only_excludes_prior_photos_and_wrong_jpeg_is_not_accepted() -> Result<(), String> {
    let (core, mut shell) = partial();
    shell.run(
        &core,
        Event::SetAutoCopy {
            destination: target(),
            mode: CopyMode::NewOnly,
        },
    )?;
    assert_eq!(core.view().error, None);
    let summary = core
        .catalog
        .read(|tx| LibrarySummary {}.read(tx, &copy_session(), 0))
        .map_err(|e| e.to_string())?;
    assert!(!summary.auto_copies.first().ok_or("rule")?.advance);
    let mut gap = find_gaps(&core)?.pop().ok_or("no gap")?;
    gap.jpeg.asset_id = RAW.into();
    shell.run(&core, repair_event(gap))?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.writes, 0);
    Ok(())
}

#[test]
fn repair_rechecks_jpeg_before_sending_raw() -> Result<(), String> {
    let (core, mut shell) = partial();
    let gap = find_gaps(&core)?.pop().ok_or("no gap")?;
    shell.pair.as_mut().ok_or("pair")?.fault = Fault::ChangeBytes;
    shell.run(&core, repair_event(gap))?;
    assert!(core.view().error.is_some());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (0, 0, 0)
    );
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 0);
    Ok(())
}

#[test]
fn raw_rule_drains_verified_pair_and_switches_off() -> Result<(), String> {
    let (core, mut shell) = partial();
    let status = || {
        core.catalog
            .read(|tx| LibrarySummary {}.read(tx, &copy_session(), 0))
            .map(|summary| summary.auto_copies)
            .map_err(|e| e.to_string())
    };
    let set = |mode| Event::SetAutoCopy {
        destination: target(),
        mode,
    };
    shell.run(&core, set(CopyMode::RawGaps))?;
    let key = status()?.pop().ok_or("rule")?.next.ok_or("no candidate")?;
    shell.run(
        &core,
        Event::CopyNext {
            keys: vec![key],
            destination: target(),
            repair: None,
            id: "raw-auto".into(),
            now: 100.,
        },
    )?;
    assert_eq!(core.view().error, None);
    let result = status()?.pop().ok_or("rule")?;
    assert_eq!(
        (result.copied, result.skipped, result.paused, result.advance),
        (1, 0, false, false)
    );
    assert_eq!((shell.writes, shell.deleted), (1, 0));
    shell.run(&core, set(CopyMode::Off))?;
    assert!(status()?.is_empty());
    Ok(())
}

fn copy_status(core: &TestCore) -> Result<suwop_core::query::CopyStatus, String> {
    core.catalog
        .read(|tx| LibrarySummary {}.read(tx, &copy_session(), 0))
        .map_err(|e| e.to_string())?
        .auto_copies
        .pop()
        .ok_or("missing rule".into())
}
fn automatic_event(core: &TestCore) -> Result<Event, String> {
    Ok(Event::CopyNext {
        keys: copy_status(core)?.next.into_iter().collect(),
        destination: target(),
        repair: None,
        id: "worker".into(),
        now: 101.,
    })
}
fn interrupt_export(core: &TestCore, shell: &mut Shell) -> Result<(), String> {
    let mut effects = core.process_event(automatic_event(core)?);
    loop {
        let [Effect::Io(request)] = effects.as_slice() else {
            return Err("expected source read".into());
        };
        let export = matches!(request.operation, ShellOperation::AppleExport { .. });
        let reply = shell.handle(request.operation.clone())?;
        if export {
            core.apple_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        effects = resolve_scan(core, &mut effects, reply)?;
        if export {
            return shell.drain(core, effects);
        }
    }
}

#[test]
fn notice_before_receipt_replans_without_replaying_a_write() -> Result<(), String> {
    let (core, mut shell) = partial();
    shell.run(
        &core,
        Event::SetAutoCopy {
            destination: target(),
            mode: CopyMode::RawGaps,
        },
    )?;
    let next = copy_status(&core)?.next;
    interrupt_export(&core, &mut shell)?;
    assert_eq!(shell.writes, 0);
    assert_eq!(core.view().error, None);
    assert_eq!(copy_status(&core)?.next, next);
    shell.run(&core, automatic_event(&core)?)?;
    assert_eq!(copy_status(&core)?.copied, 1);
    assert_eq!(shell.writes, 1);
    Ok(())
}
#[test]
fn repeated_interruption_or_started_journal_stays_paused() -> Result<(), String> {
    for started in [false, true] {
        let (core, mut shell) = partial();
        shell.run(
            &core,
            Event::SetAutoCopy {
                destination: target(),
                mode: CopyMode::RawGaps,
            },
        )?;
        if started {
            shell.observe_write = Some(ObserveWrite::Post);
            shell.run(&core, automatic_event(&core)?)?;
            assert_eq!(core.receipt("worker")?.phase, TransferPhase::Copying);
        } else {
            for _ in 0..3 {
                interrupt_export(&core, &mut shell)?;
            }
        }
        assert!(core.view().error.is_some());
        assert!(copy_status(&core)?.paused);
        assert_eq!(shell.writes, 0);
    }
    Ok(())
}

#[test]
fn raw_backfill_keeps_activation_boundary_through_pause_and_new_arrivals() -> Result<(), String> {
    let (core, mut shell) = partial();
    let insert = |id: &str| -> Result<AssetKey, String> {
        let mut asset = Shell::new().source.assets[0].clone();
        asset.key.asset_id = id.to_owned();
        asset.resources[0].sha1 = None;
        let key = asset.key.clone();
        core.catalog
            .write(|tx| {
                let scope = tx.scope(Provider::Apple, "apple")?;
                tx.upsert_assets(scope, &[asset], suwop_repository::Upsert::Verified)?;
                tx.set_apple_gate(true)
            })
            .map_err(|e| e.to_string())?;
        Ok(key)
    };
    let _existing = insert("already-here")?;
    let enable = Event::SetAutoCopy {
        destination: target(),
        mode: CopyMode::RawThenNew,
    };
    shell.run(&core, enable.clone())?;
    let added = insert("new-during-backfill")?;
    for _ in 0..3 {
        interrupt_export(&core, &mut shell)?;
    }
    assert!(copy_status(&core)?.paused);
    shell.run(&core, enable)?;
    assert_eq!(
        copy_status(&core)?.next,
        Some(shell.source.assets[0].key.clone())
    );
    shell.run(&core, automatic_event(&core)?)?;
    assert_eq!(core.view().error, None);
    let status = copy_status(&core)?;
    assert!(status.advance && status.next.is_none());
    shell.run(&core, automatic_event(&core)?)?;
    let ready = copy_status(&core)?;
    assert_eq!(ready.mode, CopyMode::NewOnly);
    assert_eq!(ready.next, Some(added));
    assert_eq!(ready.copied, 1);
    assert_eq!((shell.writes, shell.deleted), (1, 0));
    Ok(())
}

#[test]
fn explicit_recovery_of_uploaded_raw_does_not_post_either_original() -> Result<(), String> {
    let (core, mut shell) = partial();
    let gap = find_gaps(&core)?.pop().ok_or("gap")?;
    shell.observe_write = Some(ObserveWrite::Created);
    shell.run(&core, repair_event(gap.clone()))?;
    assert_eq!(core.receipt("repair")?.phase, TransferPhase::Copying);
    assert_eq!((shell.writes, shell.metadata_writes), (1, 0));
    let mut raw = core.asset(&gap.jpeg)?;
    raw.key.asset_id = RAW.into();
    raw.resources = vec![shell.source.files[1].resource.clone()];
    raw.name = raw.resources[0].name.clone();
    let key = raw.key.clone();
    core.catalog
        .write(|tx| {
            let scope = tx.scope(Provider::Immich, "immich")?;
            tx.upsert_assets(scope, &[raw], suwop_repository::Upsert::Verified)
        })
        .map_err(|e| e.to_string())?;
    let row = find_gaps(&core)?.pop().ok_or("pending pair")?;
    assert_eq!(row.resume_raw, Some(key.clone()));
    shell.run(
        &core,
        Event::RepairRawStack {
            keys: vec![gap.source.clone()],
            destination: target(),
            id: "99999999-9999-4999-8999-999999999999".into(),
            revision: core.asset(&gap.source)?.revision,
            jpeg: gap.jpeg.clone(),
            raw: key,
        },
    )?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.pair.as_ref().ok_or("pair")?.stacks, 0);
    shell.run(&core, repair_event(gap))?;
    assert!(core.view().error.is_some());
    shell.confirm = Some(true);
    shell.run(&core, repair_event(row.clone()))?;
    assert_eq!(core.view().error, None);
    assert_eq!(core.receipt("repair")?.phase, TransferPhase::Copied);
    assert!(core.view().state.pending_uploads.is_empty());
    shell.run(&core, repair_event(row))?;
    assert!(core.view().error.is_some());
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (1, 1, 0)
    );
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 1);
    Ok(())
}

fn copy_originals_event(shell: &Shell, id: &str) -> Event {
    let a = &shell.source.assets[0];
    Event::CopyOriginals {
        keys: vec![a.key.clone()],
        destination: target(),
        revision: a.revision.clone(),
        originals: a
            .originals()
            .map(|r| {
                (
                    r.role,
                    r.sha1.clone().unwrap_or_default(),
                    r.bytes.unwrap_or_default(),
                )
            })
            .collect(),
        id: id.into(),
        now: 100.,
    }
}

#[test]
fn planned_originals_verify_both_members_once_and_never_delete() -> Result<(), String> {
    let (core, mut shell) = original_copy_fixture(false);
    shell.run(&core, copy_originals_event(&shell, "planned"))?;
    assert_eq!(core.view().error, None);
    assert_eq!(core.receipt("planned")?.phase, TransferPhase::Copied);
    assert_eq!(core.receipt("planned")?.intent, TransferIntent::Copy);
    shell.run(&core, copy_originals_event(&shell, "another"))?;
    assert!(core.view().error.is_some());
    assert_eq!(
        (
            shell.writes,
            shell.deleted,
            shell.pair.ok_or("pair")?.stacks
        ),
        (2, 0, 1)
    );
    Ok(())
}

#[test]
fn planned_originals_reject_stale_partial_or_changed_export_before_upload() -> Result<(), String> {
    for case in 0..5 {
        let (core, mut shell) = original_copy_fixture(case == 0);
        let mut event = copy_originals_event(&shell, "planned");
        if let Event::CopyOriginals {
            originals,
            revision,
            ..
        } = &mut event
        {
            match case {
                1 => revision.push('!'),
                2 => originals.truncate(1),
                3 => originals[0].2 += 1,
                4 => shell.source.assets[0].revision.push('!'),
                _ => {}
            }
        }
        shell.run(&core, event)?;
        assert!(core.view().error.is_some());
        assert_eq!((shell.writes, shell.deleted), (0, 0));
        assert!(core.receipt("planned").is_err());
    }
    Ok(())
}

#[test]
fn planned_originals_authority_change_while_allocating_token_leaves_no_upload_intent()
-> Result<(), String> {
    let (core, mut shell) = original_copy_fixture(false);
    let mut effects = core.process_event(copy_originals_event(&shell, "planned"));
    loop {
        let [Effect::Io(request)] = effects.as_slice() else {
            return Err("expected token request".into());
        };
        let token = matches!(request.operation, ShellOperation::RandomId);
        let reply = shell.handle(request.operation.clone())?;
        if token {
            core.apple_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        effects = resolve_scan(&core, &mut effects, reply)?;
        if token {
            shell.drain(&core, effects)?;
            break;
        }
    }
    assert!(core.view().error.is_some());
    assert_eq!(shell.writes, 0);
    assert!(core.view().state.upload_intents.is_empty());
    Ok(())
}

#[test]
fn planned_originals_reobserve_after_download_and_restore_the_fence() -> Result<(), String> {
    for case in 0..5 {
        let (core, mut shell) = original_copy_fixture(false);
        let mut effects = core.process_event(copy_originals_event(&shell, "planned"));
        let mut observed = false;
        while let [Effect::Io(request)] = effects.as_slice() {
            let reply = match &request.operation {
                ShellOperation::AppleExport { .. } => {
                    let event = if case == 3 {
                        Event::AppleChanged
                    } else {
                        Event::AppleHistoryChanged { now: 101. }
                    };
                    let notice = core.process_event(event);
                    resolve_notice(&core, &mut shell, notice)?;
                    shell.handle(request.operation.clone())?
                }
                ShellOperation::AppleMetadataObserve { .. } => {
                    observed = true;
                    let mut a = shell.source.assets[0].clone();
                    match case {
                        1 => a.apple_visibility = suwop_core::domain::AppleVisibility::Hidden,
                        2 => a.revision.push('!'),
                        4 => {
                            let notice =
                                core.process_event(Event::AppleHistoryChanged { now: 102. });
                            resolve_notice(&core, &mut shell, notice)?;
                        }
                        _ => {}
                    }
                    described(&[a])
                }
                _ => shell.handle(request.operation.clone())?,
            };
            effects = resolve_scan(&core, &mut effects, reply)?;
            if observed {
                shell.drain(&core, effects)?;
                break;
            }
        }
        if case == 0 {
            assert!(observed);
            assert_eq!(core.view().error, None);
            assert_eq!(core.receipt("planned")?.phase, TransferPhase::Copied);
        } else {
            assert!(core.view().error.is_some(), "case {case}");
            assert_eq!(shell.writes, 0);
            assert!(core.receipt("planned").is_err());
        }
    }
    Ok(())
}

fn resolve_notice(
    core: &TestCore,
    shell: &mut Shell,
    mut effects: Vec<Effect>,
) -> Result<(), String> {
    while let [Effect::Io(request)] = effects.as_slice() {
        let reply = shell.handle(request.operation.clone())?;
        effects = resolve_scan(core, &mut effects, reply)?;
    }
    assert!(effects.is_empty());
    Ok(())
}

#[test]
fn planned_originals_repeat_only_the_download_after_exif_enrichment() -> Result<(), String> {
    let (core, mut shell) = original_copy_fixture(false);
    shell.pair.as_mut().ok_or("pair")?.fault = Fault::Enrich;
    shell.run(&core, copy_originals_event(&shell, "planned"))?;
    assert_eq!(core.view().error, None);
    assert_eq!(core.receipt("planned")?.phase, TransferPhase::Copied);
    assert_eq!((shell.writes, shell.deleted), (2, 0));
    let pair = shell.pair.ok_or("pair")?;
    assert!(pair.downloads >= 3);
    assert_eq!(pair.stacks, 1);
    Ok(())
}

#[test]
fn planned_originals_confirm_existing_pair_without_any_new_write() -> Result<(), String> {
    let (core, mut shell) = original_copy_fixture(false);
    shell.pair.as_mut().ok_or("pair")?.fault = Fault::Lost;
    shell.run(&core, copy_originals_event(&shell, "planned"))?;
    assert_eq!(core.receipt("planned")?.phase, TransferPhase::Copying);
    let source = shell.source.assets[0].clone();
    let verify = || Event::VerifyOriginals {
        keys: vec![source.key.clone()],
        id: "planned".into(),
        workspace: "check".into(),
    };
    shell.run(&core, verify())?;
    assert!(core.view().error.is_some());
    let mut rows = Vec::new();
    for (r, id) in source.originals().zip([ID, RAW]) {
        let mut asset = source.clone();
        asset.key = AssetKey {
            provider: Provider::Immich,
            scope: "immich".into(),
            asset_id: id.into(),
        };
        asset.name = r.name.clone();
        asset.resources = vec![r.clone()];
        asset.immich_visibility = Some(suwop_repository::model::ImmichVisibility::Timeline);
        rows.push(asset);
    }
    core.catalog
        .write(|tx| {
            let scope = tx.scope(Provider::Immich, "immich")?;
            tx.upsert_assets(scope, &rows, suwop_repository::Upsert::Verified)
        })
        .map_err(|e| e.to_string())?;
    let writes = (shell.writes, shell.metadata_writes, shell.deleted);
    shell.pair.as_mut().ok_or("pair")?.published = true;
    shell.pair.as_mut().ok_or("pair")?.stacked = false;
    shell.run(&core, verify())?;
    assert!(core.view().error.is_some());
    shell.pair.as_mut().ok_or("pair")?.stacked = true;
    shell.run(&core, verify())?;
    assert_eq!(core.view().error, None);
    assert_eq!(core.receipt("planned")?.phase, TransferPhase::Copied);
    assert_eq!(writes, (shell.writes, shell.metadata_writes, shell.deleted));
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 1);
    Ok(())
}

mod raw_savings;
mod repair;
