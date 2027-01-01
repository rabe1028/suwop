use super::*;
use suwop_core::domain::{AppleFacts, ImmichStackMembership, ImmichStackState};

const OPERATION: &str = "88888888-8888-4888-8888-888888888888";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RawFault {
    #[default]
    None,
    InvalidPair,
    MetadataDrift,
    AlbumUnavailable,
    AlbumDrift,
    Stack,
    RemoteBytes,
}

struct RawDiagnosis {
    shell: Shell,
    fault: RawFault,
    inspections: usize,
    cleanups: usize,
    reports: Vec<(String, u64, u64, u64, String)>,
}

impl RawDiagnosis {
    fn fixture() -> (TestCore, Self) {
        let (core, mut shell) = original_copy_fixture(true);
        shell.pair = Some(Pair {
            stacked: true,
            published: true,
            ..Pair::default()
        });
        let original = &shell.source.assets[0];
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
                asset.immich_visibility = Some(suwop_repository::model::ImmichVisibility::Timeline);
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
                    tx.upsert_assets(scope, &remote, suwop_repository::Upsert::Verified)
                })
                .is_ok()
        );
        (
            core,
            Self {
                shell,
                fault: RawFault::None,
                inspections: 0,
                cleanups: 0,
                reports: vec![],
            },
        )
    }

    fn source(&self) -> AssetKey {
        self.shell.source.assets[0].key.clone()
    }

    fn run(&mut self, core: &TestCore, key: AssetKey) -> Result<(), String> {
        let seq = core.catalog.seq();
        let inspections = self.inspections;
        let mut effects = core.process_event(Event::DiagnoseAppleRaw {
            keys: vec![key],
            destination: target(),
            id: OPERATION.into(),
        });
        while let Some(effect) = effects.pop() {
            let Effect::Io(mut request) = effect;
            let response = match self.handle(request.operation.clone(), inspections) {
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
        assert_eq!(core.catalog.seq(), seq, "diagnosis changed the catalog");
        Ok(())
    }

    fn handle(
        &mut self,
        operation: ShellOperation,
        prior_inspections: usize,
    ) -> Result<Value, ShellFailure> {
        match operation {
            ShellOperation::AppleRawInspect { source } => {
                assert_eq!(source, self.source());
                self.inspections += 1;
                let after = self.inspections > prior_inspections + 1;
                let mut asset = self.shell.source.assets[0].clone();
                if after && self.fault == RawFault::MetadataDrift {
                    asset.is_favorite = !asset.is_favorite;
                }
                if self.fault == RawFault::InvalidPair {
                    asset.resources.truncate(1);
                }
                let facts = AppleFacts {
                    asset,
                    full_access: true,
                    can_delete: true,
                    burst: false,
                    shared: false,
                    live: false,
                    metadata: None,
                };
                let id = if after && self.fault == RawFault::AlbumDrift {
                    "other-album"
                } else {
                    "album"
                };
                Ok(json!({
                    "source": facts,
                    "jpeg": true,
                    "albums": [{"id": id, "editable": self.fault != RawFault::AlbumUnavailable}],
                }))
            }
            ShellOperation::ShowRawDiagnosis {
                name,
                raw_bytes,
                jpeg_bytes,
                albums,
                destination,
            } => {
                assert_eq!(self.inspections, prior_inspections + 2);
                self.reports
                    .push((name, raw_bytes, jpeg_bytes, albums, destination));
                Ok(Value::Null)
            }
            ShellOperation::Http(ref request) => {
                assert_eq!(request.method, "GET", "Immich write during diagnosis");
                self.shell.handle(operation)
            }
            ShellOperation::Cleanup { ref path } => {
                assert_eq!(path, "/tmp/test-workspace");
                self.cleanups += 1;
                self.shell.handle(operation)
            }
            ShellOperation::HashFile { .. }
                if self.fault == RawFault::RemoteBytes
                    && self.shell.pair.as_ref().is_some_and(|pair| pair.raw) =>
            {
                let mut signature = self.shell.source.files[1].signature.clone();
                signature.sha256 = "b".repeat(64);
                Ok(json!(HashResult {
                    sha1: "2".repeat(40),
                    signature,
                }))
            }
            ShellOperation::Workspace { .. }
            | ShellOperation::AppleExport { .. }
            | ShellOperation::HashFile { .. } => self.shell.handle(operation),
            other => unreachable!("unexpected effect during read-only RAW diagnosis: {other:?}"),
        }
    }
}

#[test]
fn diagnoses_verified_pair_and_repeats_the_reads_without_mutation() -> Result<(), String> {
    let (core, mut native) = RawDiagnosis::fixture();
    let report = ("test.jpg".into(), 12, 12, 1, "https://test/api".into());
    let source = native.source();

    native.run(&core, source.clone())?;
    assert_eq!(core.view().error, None);
    assert_eq!(native.reports, std::slice::from_ref(&report));
    assert_eq!((native.inspections, native.cleanups), (2, 1));
    let reads = native.shell.http_requests;
    assert!(reads > 0);
    assert_eq!(native.shell.pair.as_ref().ok_or("pair")?.downloads, 2);

    native.run(&core, source)?;
    assert_eq!(core.view().error, None);
    assert_eq!(native.reports, [report.clone(), report]);
    assert_eq!((native.inspections, native.cleanups), (4, 2));
    assert_eq!(native.shell.http_requests, reads * 2);
    assert_eq!(native.shell.pair.as_ref().ok_or("pair")?.downloads, 4);
    Ok(())
}

#[test]
fn withholds_report_when_source_or_archive_proof_fails() -> Result<(), String> {
    for fault in [
        RawFault::InvalidPair,
        RawFault::MetadataDrift,
        RawFault::AlbumUnavailable,
        RawFault::AlbumDrift,
        RawFault::Stack,
        RawFault::RemoteBytes,
    ] {
        let (core, mut native) = RawDiagnosis::fixture();
        native.fault = fault;
        if fault == RawFault::Stack {
            native.shell.pair.as_mut().ok_or("pair")?.stacked = false;
        }
        native.run(&core, native.source())?;
        assert!(core.view().error.is_some(), "{fault:?}");
        assert!(native.reports.is_empty(), "{fault:?}");
        if matches!(fault, RawFault::InvalidPair | RawFault::AlbumUnavailable) {
            assert_eq!((native.inspections, native.cleanups), (1, 0), "{fault:?}");
            assert_eq!(native.shell.http_requests, 0);
        } else {
            assert_eq!(native.cleanups, 1, "{fault:?}");
        }
        if matches!(fault, RawFault::MetadataDrift | RawFault::AlbumDrift) {
            assert_eq!(native.inspections, 2, "{fault:?}");
            assert_eq!(native.shell.pair.as_ref().ok_or("pair")?.downloads, 2);
        }
    }
    Ok(())
}

#[test]
fn rejects_an_unknown_source_before_inspection() -> Result<(), String> {
    let (core, mut native) = RawDiagnosis::fixture();
    let mut source = native.source();
    source.asset_id = "missing-photo".into();
    native.run(&core, source)?;
    assert!(core.view().error.is_some());
    assert_eq!(native.reports, []);
    assert_eq!(native.inspections, 0);
    assert_eq!(native.shell.http_requests, 0);
    Ok(())
}

#[test]
fn retired_raw_mutation_commands_are_rejected_at_the_serialized_boundary() {
    let (_, native) = RawDiagnosis::fixture();
    let event = serde_json::from_value::<Event>(json!({
        "type": "saveAppleRaw",
        "keys": [native.source()],
        "destination": target(),
        "id": OPERATION,
        "intent": TransferIntent::Move,
    }));
    assert!(event.is_err_and(|error| error.to_string().contains("unknown variant")));

    for action in ["inspect", "create", "delete"] {
        let operation = serde_json::from_value::<ShellOperation>(json!({
            "type": "appleRawReplacement",
            "data": {
                "action": action,
                "source": native.source(),
                "replacement": null,
                "expected": null,
                "file": null,
                "jpegName": "Suwop-old.jpg",
            },
        }));
        assert!(operation.is_err_and(|error| error.to_string().contains("unknown variant")));
    }
}
