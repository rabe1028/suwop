use super::*;
use suwop_core::domain::ImmichStackState;

const REPAIR: &str = "77777777-7777-4777-8777-777777777777";
const DUPLICATE: &str = "88888888-8888-4888-8888-888888888888";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RepairFault {
    #[default]
    None,
    StaleRevision,
    ChangedApple,
    DuplicateJpeg,
    DuplicateRaw,
    WrongRawBytes,
    WrongRawSize,
    WrongOwner,
    UnknownStack,
    ExistingStack,
    ConcurrentStack,
    MissingReadback,
}

#[derive(Debug, PartialEq, Eq)]
enum Observation {
    AppleExport,
    ImmichOriginal(bool),
    Stack,
    Readback(bool),
}

fn repair_fixture(fault: RepairFault) -> Result<(TestCore, Shell, Event), String> {
    let (core, mut shell) = original_copy_fixture(true);
    let source = &shell.source.assets[0];
    let jpeg = AssetKey {
        provider: Provider::Immich,
        scope: "immich".into(),
        asset_id: ID.into(),
    };
    let raw = AssetKey {
        asset_id: RAW.into(),
        ..jpeg.clone()
    };
    let mut raw_asset = source.clone();
    raw_asset.key = raw.clone();
    raw_asset.resources = vec![source.resources[1].clone()];
    raw_asset.name.clone_from(&raw_asset.resources[0].name);
    raw_asset.immich_stack = ImmichStackState::Unstacked;
    raw_asset.immich_visibility = Some(suwop_repository::model::ImmichVisibility::Timeline);
    let mut additions = vec![raw_asset.clone()];
    if matches!(
        fault,
        RepairFault::DuplicateJpeg | RepairFault::DuplicateRaw
    ) {
        let mut duplicate = if fault == RepairFault::DuplicateJpeg {
            core.asset(&jpeg)?
        } else {
            raw_asset
        };
        duplicate.key.asset_id = DUPLICATE.into();
        additions.push(duplicate);
    }
    core.catalog
        .write(|tx| {
            let scope = tx.scope(Provider::Immich, "immich")?;
            tx.upsert_assets(scope, &additions, suwop_repository::Upsert::Verified)
        })
        .map_err(|error| error.to_string())?;
    let event = Event::RepairRawStack {
        keys: vec![source.key.clone()],
        destination: target(),
        id: REPAIR.into(),
        revision: if fault == RepairFault::StaleRevision {
            "older-apple-revision".into()
        } else {
            source.revision.clone()
        },
        jpeg,
        raw,
    };
    let pair = shell.pair.as_mut().ok_or("pair")?;
    pair.stacked = fault == RepairFault::ExistingStack;
    if fault == RepairFault::MissingReadback {
        pair.fault = Fault::ReadbackFailed;
    }
    if fault == RepairFault::ChangedApple {
        shell.source.assets[0].revision.push('!');
    }
    Ok((core, shell, event))
}

fn run_repair(
    core: &TestCore,
    shell: &mut Shell,
    event: Event,
    fault: RepairFault,
    reverse_export: bool,
) -> Result<Vec<Observation>, String> {
    let mut observations = vec![];
    let mut raw_reads_after_download = 0;
    let mut effects = core.process_event(event);
    while let Some(Effect::Io(mut request)) = effects.pop() {
        let operation = request.operation.clone();
        let reply = match &operation {
            ShellOperation::AppleExport { .. } => {
                observations.push(Observation::AppleExport);
                if reverse_export {
                    let mut exported = shell.source.clone();
                    exported.files.reverse();
                    Ok(json!(exported))
                } else {
                    shell.handle(operation)
                }
            }
            ShellOperation::Http(http) => {
                let raw = http.url.ends_with(RAW);
                if http.method == "POST" {
                    assert!(http.url.ends_with("/stacks"), "unexpected HTTP write");
                    assert!(http.files.is_empty());
                    assert_eq!(http.body, Some(json!({"assetIds":[ID,RAW]})));
                    observations.push(Observation::Stack);
                } else {
                    assert_eq!(http.method, "GET", "unexpected HTTP write");
                    if http.download_path.is_some() {
                        observations.push(Observation::ImmichOriginal(http.url.contains(RAW)));
                    } else if (http.url.ends_with(ID) || raw)
                        && observations.contains(&Observation::Stack)
                    {
                        observations.push(Observation::Readback(raw));
                    }
                }
                if raw && shell.pair.as_ref().is_some_and(|pair| pair.downloads == 2) {
                    raw_reads_after_download += 1;
                }
                if fault == RepairFault::ConcurrentStack && raw_reads_after_download == 2 {
                    // Let the download's RAW readback finish before simulating a new stack.
                    shell.pair.as_mut().ok_or("pair")?.fault = Fault::Conflict;
                }
                shell.handle(operation).map(|mut response| {
                    if raw && let Some(asset) = response["body"].as_object_mut() {
                        if fault == RepairFault::UnknownStack {
                            asset.remove("stack");
                        }
                        if fault == RepairFault::WrongOwner {
                            asset.insert("ownerId".into(), json!(DUPLICATE));
                        }
                    }
                    response
                })
            }
            ShellOperation::HashFile { .. }
                if matches!(
                    fault,
                    RepairFault::WrongRawBytes | RepairFault::WrongRawSize
                ) && shell.pair.as_ref().is_some_and(|pair| pair.raw) =>
            {
                // Metadata and SHA-1 still match. The downloaded file signature does not.
                let mut signature = shell.source.files[1].signature.clone();
                if fault == RepairFault::WrongRawBytes {
                    signature.sha256 = "b".repeat(64);
                } else {
                    signature.bytes += 1;
                }
                Ok(json!(HashResult {
                    sha1: "2".repeat(40),
                    signature,
                }))
            }
            ShellOperation::AppleMetadataObserve { .. }
            | ShellOperation::Workspace { .. }
            | ShellOperation::Cleanup { .. }
            | ShellOperation::Wait { .. }
            | ShellOperation::HashFile { .. } => shell.handle(operation),
            other => {
                return Err(format!(
                    "unexpected effect during RAW stack repair: {other:?}"
                ));
            }
        };
        let response = match reply {
            Ok(value) => ShellResponse {
                value: Some(value),
                error: None,
            },
            Err(error) => ShellResponse {
                value: None,
                error: Some(error),
            },
        };
        effects.extend(
            core.resolve(&mut request, response)
                .map_err(|error| error.to_string())?,
        );
    }
    check_no_transfer(core, shell)?;
    Ok(observations)
}

fn check_no_transfer(core: &TestCore, shell: &Shell) -> Result<(), String> {
    assert!(!core.view().busy);
    assert_eq!(
        (shell.writes, shell.metadata_writes, shell.deleted),
        (0, 0, 0)
    );
    assert_eq!(
        core.catalog
            .read(|tx| tx.transfer_history(None, 50))
            .map_err(|error| error.to_string())?
            .len(),
        0
    );
    assert!(core.view().state.pending_uploads.is_empty());
    assert!(core.view().state.upload_intents.is_empty());
    Ok(())
}

#[test]
fn repair_verifies_both_originals_and_creates_only_the_stack() -> Result<(), String> {
    let fault = RepairFault::None;
    let (core, mut shell, event) = repair_fixture(fault)?;
    let observations = run_repair(&core, &mut shell, event, fault, false)?;
    assert_eq!(core.view().error, None);
    let (before, after) = observations.split_at(
        observations
            .iter()
            .position(|item| *item == Observation::Stack)
            .ok_or("missing stack POST")?,
    );
    assert!(before.contains(&Observation::AppleExport));
    assert!(before.contains(&Observation::ImmichOriginal(false)));
    assert!(before.contains(&Observation::ImmichOriginal(true)));
    assert_eq!(shell.pair.as_ref().ok_or("pair")?.stacks, 1);
    assert!(after.contains(&Observation::Readback(false)));
    assert!(after.contains(&Observation::Readback(true)));
    Ok(())
}

#[test]
fn repair_rejects_changed_ambiguous_or_stacked_assets_without_posting() -> Result<(), String> {
    for fault in [
        RepairFault::StaleRevision,
        RepairFault::ChangedApple,
        RepairFault::DuplicateJpeg,
        RepairFault::DuplicateRaw,
        RepairFault::WrongRawBytes,
        RepairFault::WrongOwner,
        RepairFault::UnknownStack,
        RepairFault::ExistingStack,
        RepairFault::ConcurrentStack,
    ] {
        let (core, mut shell, event) = repair_fixture(fault)?;
        let observations = run_repair(&core, &mut shell, event, fault, false)?;
        assert!(core.view().error.is_some(), "{fault:?}");
        assert!(!observations.contains(&Observation::Stack), "{fault:?}");
        if fault == RepairFault::WrongRawBytes {
            assert!(observations.contains(&Observation::ImmichOriginal(true)));
        }
    }
    Ok(())
}

#[test]
fn repair_requires_matching_stack_readback_after_posting() -> Result<(), String> {
    let fault = RepairFault::MissingReadback;
    let (core, mut shell, event) = repair_fixture(fault)?;
    let observations = run_repair(&core, &mut shell, event, fault, false)?;
    assert!(observations.contains(&Observation::Stack));
    assert!(core.view().error.is_some());
    assert_eq!(shell.pair.ok_or("pair")?.stacks, 1);
    Ok(())
}

fn apple_alternate_fixture(ids: [&str; 2]) -> Result<(TestCore, Shell, Event), String> {
    let (core, mut shell, event) = repair_fixture(RepairFault::None)?;
    for (file, id) in shell.source.files.iter_mut().zip(ids) {
        file.resource.id = id.into();
        file.resource.role = ResourceRole::Image;
    }
    let source = &mut shell.source.assets[0];
    source.resources = shell
        .source
        .files
        .iter()
        .map(|file| file.resource.clone())
        .collect();
    core.catalog
        .write(|tx| {
            let scope = tx.scope(Provider::Apple, &source.key.scope)?;
            tx.upsert_assets(
                scope,
                std::slice::from_ref(source),
                suwop_repository::Upsert::Verified,
            )
        })
        .map_err(|error| error.to_string())?;
    Ok((core, shell, event))
}

#[test]
fn photokit_alternate_matches_raw_by_resource_identifier_independent_of_export_order()
-> Result<(), String> {
    for reverse_export in [false, true] {
        let (core, mut shell, event) = apple_alternate_fixture(["0:1", "1:4"])?;
        let observations = run_repair(&core, &mut shell, event, RepairFault::None, reverse_export)?;
        assert_eq!(core.view().error, None, "reverse export: {reverse_export}");
        assert!(observations.contains(&Observation::ImmichOriginal(false)));
        assert!(observations.contains(&Observation::ImmichOriginal(true)));
        assert_eq!(shell.pair.ok_or("pair")?.stacks, 1);
    }
    Ok(())
}

#[test]
fn photokit_alternate_rejects_unproven_resource_identifiers() -> Result<(), String> {
    for ids in [["0:1", "1:1"], ["1:4", "0:1"]] {
        let (core, mut shell, event) = apple_alternate_fixture(ids)?;
        let observations = run_repair(&core, &mut shell, event, RepairFault::None, false)?;
        assert!(core.view().error.is_some(), "{ids:?}");
        assert!(!observations.contains(&Observation::Stack), "{ids:?}");
    }
    Ok(())
}

#[test]
fn photokit_alternate_requires_matching_sha256_and_byte_count() -> Result<(), String> {
    for fault in [RepairFault::WrongRawBytes, RepairFault::WrongRawSize] {
        let (core, mut shell, event) = apple_alternate_fixture(["0:1", "1:4"])?;
        let observations = run_repair(&core, &mut shell, event, fault, false)?;
        assert!(
            observations.contains(&Observation::ImmichOriginal(true)),
            "{fault:?}"
        );
        assert!(core.view().error.is_some(), "{fault:?}");
        assert!(!observations.contains(&Observation::Stack), "{fault:?}");
    }
    Ok(())
}

fn inspect_event(source: &StoredAsset) -> Event {
    Event::InspectOriginals {
        keys: vec![source.key.clone()],
        destination: target(),
        id: REPAIR.into(),
        revision: source.revision.clone(),
    }
}

fn answer_inspection(
    core: &TestCore,
    source: &StoredAsset,
    fresh: &StoredAsset,
) -> Result<(), String> {
    let mut effects = core.process_event(inspect_event(source));
    let [Effect::Io(request)] = effects.as_mut_slice() else {
        return Err("expected one Apple fingerprint request".into());
    };
    let ShellOperation::AppleFingerprint {
        keys,
        network,
        expected,
    } = &request.operation
    else {
        return Err(format!(
            "unexpected inspection effect: {:?}",
            request.operation
        ));
    };
    assert_eq!(keys, std::slice::from_ref(&source.key));
    assert!(*network);
    assert_eq!(expected.as_deref(), Some(source.revision.as_str()));
    let next = core
        .resolve(
            request,
            ShellResponse {
                value: Some(json!({"visited": 1, "assets": [fresh]})),
                error: None,
            },
        )
        .map_err(|error| error.to_string())?;
    assert!(
        next.is_empty(),
        "unexpected effect after fingerprinting a RAW pair"
    );
    assert!(!core.view().busy);
    assert!(core.receipt(REPAIR).is_err());
    Ok(())
}

#[test]
fn inspect_raw_pair_fingerprints_only_the_requested_apple_revision() -> Result<(), String> {
    let (core, shell) = original_copy_fixture(true);
    let source = &shell.source.assets[0];
    assert!(source.fingerprints_complete());
    answer_inspection(&core, source, source)?;
    assert_eq!(core.view().error, None);
    Ok(())
}

#[test]
fn inspect_raw_pair_rejects_the_wrong_key_revision_or_incomplete_fingerprints() -> Result<(), String>
{
    for field in ["key", "revision", "fingerprint"] {
        let (core, shell) = original_copy_fixture(true);
        let source = &shell.source.assets[0];
        let mut fresh = source.clone();
        match field {
            "key" => fresh.key.asset_id.push('!'),
            "revision" => fresh.revision.push('!'),
            "fingerprint" => fresh.resources[1].sha1 = None,
            _ => unreachable!(),
        }
        answer_inspection(&core, source, &fresh)?;
        assert!(core.view().error.is_some(), "{field}");
    }
    Ok(())
}
