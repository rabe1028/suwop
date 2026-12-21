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
                let mut body = self.remote_asset();
                if live && raw {
                    body["type"] = json!("VIDEO");
                } else if live {
                    body["livePhotoVideoId"] = json!(RAW);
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
