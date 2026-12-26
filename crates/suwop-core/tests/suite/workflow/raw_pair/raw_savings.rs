use super::*;
use suwop_core::{
    domain::{AppleFacts, ImmichStackMembership, ImmichStackState},
    workflow::raw_savings::validate_submission,
};

const OPERATION: &str = "88888888-8888-4888-8888-888888888888";
const JPEG_NAME: &str = "Suwop-88888888-8888-4888-8888-888888888888.jpg";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RawFault {
    #[default]
    None,
    LostCreate,
    CreateNotApplied,
    LostDelete,
    DeleteNotApplied,
    ReusedCloudMaster,
    ReplacementBytes,
    Stack,
    AlbumOrder,
}

struct RawSavings {
    shell: Shell,
    replacement: TransferBundle,
    confirmed: bool,
    fault: RawFault,
    creates: usize,
    deletes: usize,
}

impl RawSavings {
    fn fixture() -> (TestCore, Self) {
        let (core, mut shell) = original_copy_fixture(true);
        shell.pair = Some(Pair {
            stacked: true,
            published: true,
            ..Pair::default()
        });
        let original = &shell.source.assets[0];
        let mut jpeg = original.clone();
        jpeg.key.asset_id = "new-photo".into();
        jpeg.revision = "replacement-revision".into();
        jpeg.name = JPEG_NAME.into();
        jpeg.resources.truncate(1);
        jpeg.resources[0].name = JPEG_NAME.into();
        let mut file = shell.source.files[0].clone();
        file.resource = jpeg.resources[0].clone();
        let replacement = TransferBundle {
            assets: vec![jpeg],
            files: vec![file],
        };
        let remote: Vec<_> = original
            .originals()
            .zip([ID, RAW])
            .map(|(resource, id)| {
                let mut asset = original.clone();
                asset.key = AssetKey {
                    provider: Provider::Immich,
                    scope: "immich".into(),
                    asset_id: id.into(),
                };
                asset.resources = vec![resource.clone()];
                asset.immich_visibility = Some(suwop_catalog::model::ImmichVisibility::Timeline);
                asset.immich_stack = ImmichStackState::Stacked;
                asset.immich_stack_membership = Some(ImmichStackMembership {
                    id: STACK.into(),
                    primary_asset_id: ID.into(),
                    asset_count: 2,
                });
                asset
            })
            .collect();
        assert!(
            core.catalog
                .write(|tx| {
                    let scope = tx.scope(Provider::Immich, "immich")?;
                    tx.upsert_assets(scope, &remote, suwop_catalog::Upsert::Verified)
                })
                .is_ok()
        );
        (
            core,
            Self {
                shell,
                replacement,
                confirmed: true,
                fault: RawFault::None,
                creates: 0,
                deletes: 0,
            },
        )
    }

    fn run(&mut self, core: &TestCore, replacement: bool) -> Result<(), String> {
        let key = if replacement {
            self.replacement.assets[0].key.clone()
        } else {
            self.shell.source.assets[0].key.clone()
        };
        let mut effects = core.process_event(Event::SaveAppleRaw {
            keys: vec![key],
            destination: target(),
            intent: TransferIntent::Move,
            id: OPERATION.into(),
        });
        while let Some(effect) = effects.pop() {
            let Effect::Io(mut request) = effect;
            let response = match self.handle(core, request.operation.clone()) {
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
        assert!(!core.view().busy);
        Ok(())
    }

    fn handle(
        &mut self,
        core: &TestCore,
        operation: ShellOperation,
    ) -> Result<Value, ShellFailure> {
        match operation {
            ShellOperation::ConfirmRawSavings {
                action, jpeg_name, ..
            } => {
                assert_eq!(jpeg_name, JPEG_NAME);
                assert!(matches!(
                    action.as_str(),
                    "prepare" | "created" | "confirm" | "archived"
                ));
                Ok(json!(self.confirmed))
            }
            ShellOperation::AppleExport { keys, .. }
                if keys == [self.replacement.assets[0].key.clone()] =>
            {
                let mut bundle = self.replacement.clone();
                if self.fault == RawFault::ReplacementBytes {
                    bundle.files[0].signature.sha256 = "b".repeat(64);
                }
                Ok(json!(bundle))
            }
            ShellOperation::AppleRawReplacement {
                action,
                source,
                replacement,
                expected,
                file,
                jpeg_name,
            } => {
                assert_eq!(source, self.shell.source.assets[0].key);
                let source = self.shell.source.assets[0].clone();
                let replacement = replacement.map(|key| {
                    let mut asset = self.replacement.assets[0].clone();
                    if self.fault == RawFault::ReusedCloudMaster {
                        asset.resources.clone_from(&source.resources);
                    }
                    assert_eq!(key, asset.key);
                    facts(asset)
                });
                let fresh = json!({
                    "source": facts(source),
                    "replacement": replacement,
                    "jpeg": true,
                    "albums": [{
                        "id": "album",
                        "editable": true,
                        "smart": false,
                        "source": 3,
                        "replacement": replacement.as_ref().map(|_| 4),
                        "order": if self.fault == RawFault::AlbumOrder { "b".repeat(64) } else { "a".repeat(64) },
                    }]
                });
                if action == "inspect" {
                    assert!(expected.is_none() && file.is_none());
                    return Ok(fresh);
                }
                assert_eq!(jpeg_name, JPEG_NAME);
                validate_submission(&json!({"expected":expected,"fresh":fresh}).to_string())?;
                match action.as_str() {
                    "create" => {
                        assert_eq!(
                            phase(core, &self.shell.source.assets[0].key)?,
                            Some("Creating".into())
                        );
                        assert!(replacement.is_none());
                        self.create_replacement(core, file.ok_or("create needs a JPEG")?.as_ref())
                    }
                    "delete" => {
                        assert_eq!(
                            phase(core, &self.shell.source.assets[0].key)?,
                            Some("Deleting".into())
                        );
                        assert!(replacement.is_some() && file.is_none());
                        self.deletes += 1;
                        if self.fault == RawFault::LostDelete {
                            return Err("lost delete callback".into());
                        }
                        if self.fault == RawFault::DeleteNotApplied {
                            return Ok(json!({"notApplied":"PhotoKit did not commit the change"}));
                        }
                        Ok(json!(true))
                    }
                    _ => unreachable!("unexpected PhotoKit action {action}"),
                }
            }
            ShellOperation::Http(ref request) => {
                assert_eq!(request.method, "GET", "Immich must stay read-only");
                self.shell.handle(operation)
            }
            ShellOperation::Workspace { .. }
            | ShellOperation::Cleanup { .. }
            | ShellOperation::AppleExport { .. }
            | ShellOperation::HashFile { .. } => self.shell.handle(operation),
            other => unreachable!("unexpected effect in RAW savings: {other:?}"),
        }
    }

    fn create_replacement(
        &mut self,
        core: &TestCore,
        file: &TransferFile,
    ) -> Result<Value, ShellFailure> {
        assert_eq!(file.resource.role, ResourceRole::Image);
        assert_eq!(file.signature, self.shell.source.files[0].signature);
        self.creates += 1;
        if self.fault == RawFault::LostCreate {
            return Err("lost create callback".into());
        }
        if self.fault == RawFault::CreateNotApplied {
            return Ok(json!({"notApplied":"No photo added"}));
        }
        let apple = &self.replacement.assets;
        core.catalog
            .write(|tx| {
                let scope = tx.scope(Provider::Apple, "apple")?;
                tx.upsert_assets(scope, apple, suwop_catalog::Upsert::Verified)
            })
            .map_err(|error| error.to_string())?;
        Ok(json!(self.replacement.assets[0].key))
    }
}

fn facts(asset: StoredAsset) -> AppleFacts {
    AppleFacts {
        asset,
        full_access: true,
        can_delete: true,
        burst: false,
        shared: false,
        live: false,
    }
}

fn phase(core: &TestCore, source: &AssetKey) -> Result<Option<String>, String> {
    core.catalog
        .read(|tx| {
            tx.kv::<Value>(&format!("raw.move.{}", source.id()))
                .map(|row| row.and_then(|r| r.value["phase"].as_str().map(str::to_owned)))
        })
        .map_err(|error| error.to_string())
}

#[test]
fn cancel_create_then_cancel_finish_and_resume_with_replacement() -> Result<(), String> {
    let (core, mut native) = RawSavings::fixture();
    let source = native.shell.source.assets[0].key.clone();
    native.confirmed = false;
    native.run(&core, false)?;
    assert_eq!(core.view().error, None);
    assert_eq!(phase(&core, &source)?, None);
    assert_eq!((native.creates, native.deletes), (0, 0));

    native.confirmed = true;
    native.run(&core, false)?;
    assert_eq!(core.view().error, None);
    assert_eq!(phase(&core, &source)?, Some("Created".into()));
    assert_eq!((native.creates, native.deletes), (1, 0));

    native.confirmed = false;
    native.run(&core, true)?;
    assert_eq!(core.view().error, None);
    assert_eq!(phase(&core, &source)?, Some("Created".into()));
    assert_eq!((native.creates, native.deletes), (1, 0));

    native.confirmed = true;
    native.run(&core, true)?;
    assert_eq!(core.view().error, None);
    assert_eq!(phase(&core, &source)?, Some("Archived".into()));
    native.run(&core, true)?;
    assert_eq!(core.view().error, None);
    assert_eq!((native.creates, native.deletes), (1, 1));
    Ok(())
}

#[test]
fn a_definite_rejection_needs_new_consent_and_copy_never_authorizes_creation() -> Result<(), String>
{
    let (core, mut native) = RawSavings::fixture();
    let source = native.shell.source.assets[0].key.clone();
    let effects = core.process_event(Event::SaveAppleRaw {
        keys: vec![source.clone()],
        destination: target(),
        intent: TransferIntent::Copy,
        id: OPERATION.into(),
    });
    assert!(effects.is_empty());
    assert!(core.view().error.is_some());
    assert!(phase(&core, &source)?.is_none());
    native.fault = RawFault::CreateNotApplied;
    native.run(&core, false)?;
    assert!(core.view().error.is_some());
    assert_eq!(phase(&core, &source)?.as_deref(), Some("NotCreated"));
    native.fault = RawFault::None;
    native.confirmed = false;
    native.run(&core, false)?;
    assert_eq!(native.creates, 1);
    native.confirmed = true;
    native.run(&core, false)?;
    assert_eq!(phase(&core, &source)?.as_deref(), Some("Created"));
    assert_eq!((native.creates, native.deletes), (2, 0));
    Ok(())
}

#[test]
fn a_new_local_id_that_reuses_the_pair_is_never_a_jpeg_replacement() -> Result<(), String> {
    let (core, mut native) = RawSavings::fixture();
    native.fault = RawFault::ReusedCloudMaster;
    native.run(&core, false)?;
    assert!(core.view().error.is_some_and(|e| e.contains("JPEG 単体")));
    native.run(&core, true)?;
    assert!(core.view().error.is_some_and(|e| e.contains("JPEG 単体")));
    assert_eq!((native.creates, native.deletes), (1, 0));
    Ok(())
}

#[test]
fn a_lost_native_reply_never_reissues_create_or_delete() -> Result<(), String> {
    for lose in [RawFault::LostCreate, RawFault::LostDelete] {
        let (core, mut native) = RawSavings::fixture();
        let source = native.shell.source.assets[0].key.clone();
        let deleting = lose == RawFault::LostDelete;
        if deleting {
            native.run(&core, false)?;
            assert_eq!(core.view().error, None);
        }
        native.fault = lose;
        native.run(&core, deleting)?;
        assert!(core.view().error.is_some(), "{lose:?}");
        let uncertain = if deleting { "Deleting" } else { "Creating" };
        assert_eq!(phase(&core, &source)?.as_deref(), Some(uncertain));
        assert_eq!((native.creates, native.deletes), (1, usize::from(deleting)));

        native.fault = RawFault::None;
        native.run(&core, false)?;
        assert!(core.view().error.is_some(), "{lose:?}");
        if deleting {
            native.run(&core, true)?;
            assert!(core.view().error.is_some(), "{lose:?}");
        }
        assert_eq!(phase(&core, &source)?.as_deref(), Some(uncertain));
        assert_eq!((native.creates, native.deletes), (1, usize::from(deleting)));
    }
    Ok(())
}

#[test]
fn confirmed_no_write_restores_created_for_a_new_manual_confirmation() -> Result<(), String> {
    let (core, mut native) = RawSavings::fixture();
    let source = native.shell.source.assets[0].key.clone();
    native.run(&core, false)?;
    assert_eq!(core.view().error, None);

    native.fault = RawFault::DeleteNotApplied;
    native.run(&core, true)?;
    assert!(core.view().error.is_some());
    assert_eq!(phase(&core, &source)?, Some("Created".into()));
    assert_eq!((native.creates, native.deletes), (1, 1));

    native.fault = RawFault::None;
    native.confirmed = false;
    native.run(&core, true)?;
    assert_eq!(core.view().error, None);
    assert_eq!((native.creates, native.deletes), (1, 1));

    native.confirmed = true;
    native.run(&core, true)?;
    assert_eq!(core.view().error, None);
    assert_eq!(phase(&core, &source)?, Some("Archived".into()));
    assert_eq!((native.creates, native.deletes), (1, 2));
    Ok(())
}

#[test]
fn finish_refuses_stack_content_or_album_drift_before_deletion() -> Result<(), String> {
    for drift in [
        RawFault::Stack,
        RawFault::ReplacementBytes,
        RawFault::AlbumOrder,
    ] {
        let (core, mut native) = RawSavings::fixture();
        let source = native.shell.source.assets[0].key.clone();
        native.run(&core, false)?;
        assert_eq!(core.view().error, None);
        native.fault = drift;
        if drift == RawFault::Stack {
            native.shell.pair.as_mut().ok_or("pair")?.stacked = false;
        }
        native.run(&core, true)?;
        assert!(core.view().error.is_some(), "{drift:?}");
        assert_eq!(phase(&core, &source)?, Some("Created".into()));
        assert_eq!((native.creates, native.deletes), (1, 0), "{drift:?}");
    }
    Ok(())
}
