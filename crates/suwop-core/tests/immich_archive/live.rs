//! PIN-unset, API-key-only ordinary archive acceptance against the isolated server.
use super::{execute, fixture_metadata, live_response};
use crate::common::full_snapshot;
use base64::Engine;
use crux_core::{Command, Core};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use suwop_core::{
    app::{Context, Effect, Event, SavedLibrary, ShellOperation, Suwop},
    domain::{AssetKey, FileSignature, PhotoResource, Provider, ResourceRole, TransferFile},
    immich::{self, HttpResponse, Session},
    immich_archive::ImmichArchiveDestination,
    protection::ProtectionScenePhase,
};
const SCENE: &str = "11111111-1111-4111-8111-111111111111";
const PIXEL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAAEUlEQVR4nGMQj179H4YZkDkAm4oMqSLhGnsAAAAASUVORK5CYII=";
#[test]
#[ignore = "requires the isolated Docker Immich harness"]
fn real_pin_unset_archive_roundtrip_preserves_two_albums_and_original() -> Result<(), String> {
    ordinary_roundtrip(FixtureMedia::Image)
}
#[test]
#[ignore = "requires the isolated Docker Immich harness"]
fn real_pin_unset_video_archive_roundtrip_preserves_two_albums_and_original() -> Result<(), String>
{
    ordinary_roundtrip(FixtureMedia::Video)
}
#[test]
#[ignore = "requires the isolated Docker Immich harness"]
fn real_ordinary_selected_motion_preserves_locked_parent() -> Result<(), String> {
    ordinary_roundtrip(FixtureMedia::LinkedMotion)
}
#[test]
#[ignore = "isolated Docker and native metadata evidence required"]
fn real_native_selected_motion_preserves_parents_albums_and_originals() -> Result<(), String> {
    ordinary_roundtrip(FixtureMedia::NativeMotion)
}
#[test]
#[ignore = "requires the isolated Docker Immich harness"]
fn real_pin_unset_selected_live_parent_preserves_motion_and_other_parent() -> Result<(), String> {
    ordinary_roundtrip(FixtureMedia::LinkedParent)
}
#[test]
#[ignore = "requires the isolated Docker Immich harness and evidence directory"]
fn real_metadata_pair_parent_archive_preserves_downloaded_native_pair() -> Result<(), String> {
    ordinary_roundtrip(FixtureMedia::NativeParent)
}
#[derive(Clone, Copy)]
enum FixtureMedia {
    Image,
    Video,
    LinkedMotion,
    NativeMotion,
    LinkedParent,
    NativeParent,
}
impl FixtureMedia {
    fn name(self) -> &'static str {
        match self {
            Self::Image => "ordinary.png",
            Self::Video => "ordinary.mp4",
            Self::LinkedMotion => "linked-motion.mp4",
            Self::NativeMotion => "synthetic-motion.mov",
            Self::LinkedParent => "linked-parent.png",
            Self::NativeParent => "native-parent.jpg",
        }
    }
    fn role(self) -> ResourceRole {
        match self {
            Self::Image | Self::LinkedParent | Self::NativeParent => ResourceRole::Image,
            Self::Video | Self::LinkedMotion | Self::NativeMotion => ResourceRole::Video,
        }
    }
    fn bytes(self) -> Result<Vec<u8>, String> {
        match self {
            Self::NativeParent => Ok(super::live_graph::native_pair_bytes()?.0),
            Self::LinkedParent => base64::engine::general_purpose::STANDARD
                .decode(super::PIXELS[0])
                .map_err(|_| "parent pixel".into()),
            Self::Image => base64::engine::general_purpose::STANDARD
                .decode(PIXEL)
                .map_err(|_| "pixel".into()),
            Self::Video => Ok(include_bytes!("../fixtures/live_graph/V.mp4").to_vec()),
            Self::LinkedMotion => Ok(include_bytes!("../fixtures/live_graph/M.mp4").to_vec()),
            Self::NativeMotion => Ok(super::live_graph::native_pair_bytes()?.1),
        }
    }
}
fn ordinary_roundtrip(media: FixtureMedia) -> Result<(), String> {
    let directory = std::env::temp_dir().join(format!(
        "suwop-archive-{}-{}",
        std::process::id(),
        media.name()
    ));
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let (session, id, albums) = setup(&agent, &directory, media)?;
    let key = AssetKey {
        provider: Provider::Immich,
        scope: session.scope.clone(),
        asset_id: id,
    };
    let core = super::live_locked_core(session.clone());
    let mut shell = ordinary_shell(&agent, &directory, &session, &key, media)?;
    activate_archive(&mut shell, &core)?;
    refresh_initial_hint(&mut shell, &core, &session, &key)?;
    for (index, to) in [
        ImmichArchiveDestination::Archive,
        ImmichArchiveDestination::Timeline,
    ]
    .into_iter()
    .enumerate()
    {
        verify_hint(&core, &key, to, &shell)?;
        super::visibility::wait_for_stable_asset(
            &agent,
            &session.request(&format!("assets/{}", key.asset_id), "GET", None),
            &key,
        )?;
        shell.run(
            &core,
            Event::PrepareImmichArchive {
                key: key.clone(),
                to,
                operation_id: if index == 0 {
                    "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
                } else {
                    "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
                }
                .into(),
                scene_id: SCENE.into(),
            },
        )?;
        assert_eq!(shell.writes, index + 1);
        assert!(!core.view().ordinary_content_keys.contains(&key));
        let state = read_state(&directory)?;
        let operation = state
            .immich_visibility_operations
            .last()
            .ok_or("ordinary journal")?;
        assert_eq!(
            operation.kind,
            suwop_core::immich_visibility::ImmichVisibilityOperationKind::OrdinaryArchive
        );
        assert_eq!(
            operation.outcome,
            suwop_core::apple_visibility::VisibilityOutcome::Applied
        );
        verify_preserved(&agent, &session, &key, &albums, &directory, media)?;
        native_controls(
            &agent,
            &session,
            &directory,
            media,
            if index == 0 {
                "after-archive"
            } else {
                "after-timeline"
            },
        )?;
        let refresh_trace_start = shell.diagnostics.trace.len();
        shell.run(
            &core,
            Event::Refresh {
                permission: false,
                now: now()?,
            },
        )?;
        assert!(core.view().ordinary_content_keys.contains(&key));
        recover_scan_revision_race(&mut shell, &core, &session, &key, to, refresh_trace_start)?;
    }
    finish_roundtrip(&shell, &agent, &session, &directory, media)
}
fn refresh_initial_hint(
    shell: &mut ArchiveShell<'_>,
    core: &Core<Suwop>,
    session: &Session,
    key: &AssetKey,
) -> Result<(), String> {
    shell.run(
        core,
        Event::Refresh {
            permission: false,
            now: now()?,
        },
    )?;
    assert_eq!(shell.writes, 0);
    assert_eq!(shell.confirmations, 0);
    assert!(
        read_state(shell.directory)?
            .immich_visibility_operations
            .is_empty()
    );
    recover_scan_revision_race(
        shell,
        core,
        session,
        key,
        ImmichArchiveDestination::Timeline,
        0,
    )
}
fn ordinary_shell<'a>(
    agent: &'a ureq::Agent,
    directory: &'a Path,
    session: &Session,
    key: &AssetKey,
    media: FixtureMedia,
) -> Result<ArchiveShell<'a>, String> {
    native_controls(agent, session, directory, media, "before")?;
    let forbidden_child = if matches!(
        media,
        FixtureMedia::LinkedParent | FixtureMedia::NativeParent
    ) {
        if matches!(media, FixtureMedia::NativeParent) {
            super::live_graph::native_parent_probe(agent, session, directory)?;
        }
        let control: Value = serde_json::from_slice(
            &std::fs::read(directory.join("parent-control.json")).map_err(|_| "parent control")?,
        )
        .map_err(|_| "parent control decode")?;
        Some(control["motion"].as_str().ok_or("motion id")?.to_owned())
    } else {
        None
    };
    Ok(ArchiveShell {
        agent,
        directory,
        writes: 0,
        confirmations: 0,
        auth_requests: 0,
        diagnostics: ScanDiagnostics {
            selected_target: key.asset_id.clone(),
            ..ScanDiagnostics::default()
        },
        media,
        selected_id: key.asset_id.clone(),
        child_reads: 0,
        forbidden_child,
    })
}
fn finish_roundtrip(
    shell: &ArchiveShell<'_>,
    agent: &ureq::Agent,
    session: &Session,
    directory: &Path,
    media: FixtureMedia,
) -> Result<(), String> {
    assert_eq!(shell.auth_requests, 0);
    assert_eq!(shell.child_reads, 0);
    assert_eq!(shell.writes, 2);
    let journal = serde_json::to_string(&read_state(directory)?).map_err(|_| "journal")?;
    assert!(!journal.contains("password"));
    assert!(!journal.contains("pinCode"));
    if matches!(media, FixtureMedia::LinkedMotion) {
        super::live_graph::verify_ordinary_linked(agent, session, directory)?;
    }
    std::fs::remove_dir_all(directory).map_err(|e| e.to_string())?;
    Ok(())
}
fn assert_expected_fixture_shape(
    asset: &suwop_core::domain::StoredAsset,
    key: &AssetKey,
    media: FixtureMedia,
    child: Option<&str>,
) -> Result<(), String> {
    let originals = asset.originals().collect::<Vec<_>>();
    match media {
        FixtureMedia::LinkedParent | FixtureMedia::NativeParent => {
            assert!(!asset.inventory_complete);
            assert_eq!(asset.resources.len(), 2);
            assert_eq!(originals.len(), 2);
            let parent = originals
                .iter()
                .find(|r| r.role == ResourceRole::Image)
                .ok_or("fixture parent original")?;
            let motion = originals
                .iter()
                .find(|r| r.role == ResourceRole::LiveVideo)
                .ok_or("fixture forward motion")?;
            assert_eq!(parent.id, key.asset_id);
            assert_eq!(Some(motion.id.as_str()), child);
            assert_ne!(parent.id, motion.id);
        }
        FixtureMedia::Image
        | FixtureMedia::Video
        | FixtureMedia::LinkedMotion
        | FixtureMedia::NativeMotion => {
            assert!(asset.inventory_complete);
            assert_eq!(originals.len(), 1);
            assert_eq!(originals[0].id, key.asset_id);
            assert_eq!(
                originals[0].role,
                if matches!(media, FixtureMedia::Image) {
                    ResourceRole::Image
                } else {
                    ResourceRole::Video
                }
            );
        }
    }
    Ok(())
}
fn recover_scan_revision_race(
    shell: &mut ArchiveShell<'_>,
    core: &Core<Suwop>,
    session: &Session,
    key: &AssetKey,
    current: ImmichArchiveDestination,
    refresh_trace_start: usize,
) -> Result<(), String> {
    let next = match current {
        ImmichArchiveDestination::Timeline => ImmichArchiveDestination::Archive,
        ImmichArchiveDestination::Archive => ImmichArchiveDestination::Timeline,
    };
    let view = core.view();
    let hint = view
        .immich_archive_actions
        .iter()
        .find(|a| &a.key == key)
        .ok_or("post-scan hint")?;
    if hint.to.is_none() {
        assert_eq!(
            hint.reason,
            Some(suwop_core::immich_visibility::ImmichVisibilityUnsupportedReason::Unknown)
        );
        let asset = view
            .state
            .snapshots
            .iter()
            .flat_map(|s| &s.assets)
            .find(|a| &a.key == key)
            .ok_or("post-scan asset")?;
        assert_eq!(
            asset.immich_stack,
            suwop_core::domain::ImmichStackState::Unknown
        );
        assert_expected_fixture_shape(asset, key, shell.media, shell.forbidden_child.as_deref())?;
        let trace = shell
            .diagnostics
            .selected_hydration_since(refresh_trace_start)
            .ok_or("selected hydration diagnostic")?;
        assert_eq!(trace["api"], "assetMetadata");
        assert_eq!(trace["status"], 200);
        assert_eq!(trace["selectedTarget"], true);
        assert_eq!(trace["searchCandidate"], true);
        assert_eq!(trace["purpose"], Value::Null);
        assert_eq!(trace["stackShape"], "null");
        for field in [
            "decode",
            "idMatch",
            "ownerIdMatch",
            "checksumMatch",
            "visibilityMatch",
            "notTrashed",
            "searchRevisionParsed",
            "freshRevisionParsed",
        ] {
            assert_eq!(trace[field], true, "{field}: {trace}");
        }
        if matches!(
            shell.media,
            FixtureMedia::LinkedParent | FixtureMedia::NativeParent
        ) {
            assert_eq!(trace["typeMatch"], true);
            assert_eq!(trace["livePhotoVideoIdMatch"], true);
        }
        assert_eq!(trace["updatedAtInstantMatch"], false);
        let writes = shell.writes;
        let confirmations = shell.confirmations;
        let journal =
            serde_json::to_value(read_state(shell.directory)?.immich_visibility_operations)
                .map_err(|_| "pre-refresh journal")?;
        // The disabled hint does not create an intent. Only read-only settling
        // and one explicit Refresh may reestablish a usable catalog revision.
        super::visibility::wait_for_stable_asset(
            shell.agent,
            &session.request(&format!("assets/{}", key.asset_id), "GET", None),
            key,
        )?;
        assert_eq!(shell.writes, writes);
        shell.run(
            core,
            Event::Refresh {
                permission: false,
                now: now()?,
            },
        )?;
        assert_eq!(shell.writes, writes);
        assert_eq!(shell.confirmations, confirmations);
        assert_eq!(
            serde_json::to_value(read_state(shell.directory)?.immich_visibility_operations)
                .map_err(|_| "post-refresh journal")?,
            journal
        );
    }
    verify_hint(core, key, next, shell)
}

fn verify_hint(
    core: &Core<Suwop>,
    key: &AssetKey,
    to: ImmichArchiveDestination,
    shell: &ArchiveShell<'_>,
) -> Result<(), String> {
    let view = core.view();
    let hint = view
        .immich_archive_actions
        .iter()
        .find(|a| &a.key == key)
        .ok_or("ordinary archive hint")?;
    let asset = view
        .state
        .snapshots
        .iter()
        .flat_map(|s| &s.assets)
        .find(|a| &a.key == key)
        .ok_or("ordinary asset")?;
    let scan_access = view
        .state
        .snapshots
        .iter()
        .find(|s| s.assets.iter().any(|a| &a.key == key))
        .map(|s| &s.access);
    let trace = &shell.diagnostics.trace;
    let evidence_write_failed = if hint.to != Some(to)
        && let Some(directory) = std::env::var_os("SUWOP_NATIVE_LIVE_EVIDENCE_DIR")
    {
        let path = std::path::PathBuf::from(directory)
            .join(format!("archive-hint-{}.json", shell.media.name()));
        let evidence = json!({
            "expected": to,
            "actual": hint.to,
            "reason": hint.reason,
            "stack": asset.immich_stack,
            "visibility": asset.immich_visibility,
            "inventoryComplete": asset.inventory_complete,
            "originals": asset.originals().count(),
            "scanAccess": scan_access,
            "safeTrace": trace,
        });
        std::fs::write(path, evidence.to_string()).is_err()
    } else {
        false
    };
    assert_eq!(
        hint.to,
        Some(to),
        "reason={:?}, stack={:?}, visibility={:?}, inventoryComplete={}, originals={}, scanAccess={scan_access:?}, safeTrace={trace:?}, evidenceWriteFailed={evidence_write_failed}",
        hint.reason,
        asset.immich_stack,
        asset.immich_visibility,
        asset.inventory_complete,
        asset.originals().count()
    );
    Ok(())
}

fn now() -> Result<f64, String> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .map_err(|e| e.to_string())
}
fn read_state(directory: &Path) -> Result<SavedLibrary, String> {
    serde_json::from_slice(&std::fs::read(directory.join("state.json")).map_err(|e| e.to_string())?)
        .map_err(|_| "state decode".into())
}
// Raw metadata stays transient in this fixture; only fixed labels and booleans
// enter the assertion trace. Never emit IDs, names, checksums, revisions or headers.
#[derive(Default)]
struct ScanDiagnostics {
    selected_target: String,
    search: Vec<Value>,
    trace: Vec<Value>,
}
impl ScanDiagnostics {
    fn selected_hydration_since(&self, start: usize) -> Option<&Value> {
        self.trace
            .get(start..)?
            .iter()
            .rev()
            .find(|trace| trace["selectedTarget"] == true)
    }

    fn observe(&mut self, request: &immich::HttpRequest, response: &Result<Value, String>) {
        let path = request.url.split("/api/").nth(1).unwrap_or("");
        let selected_target = request.method == "GET"
            && path
                .strip_prefix("assets/")
                .is_some_and(|id| id == self.selected_target);
        let Ok(response) = response else {
            self.trace
                .push(json!({"transportOk":false,"selectedTarget":selected_target}));
            return;
        };
        let status = response["status"].as_u64();
        let body = &response["body"];
        if path == "search/metadata" {
            self.search = body["assets"]["items"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            self.trace
                .push(json!({"api":"searchMetadata","method":request.method,"status":status}));
        } else if request.method == "GET"
            && let Some(id) = path.strip_prefix("assets/")
            && !id.contains('/')
            && !id.contains('?')
        {
            let source = self
                .search
                .iter()
                .find(|asset| asset["id"].as_str() == Some(id));
            let decode = serde_json::from_value::<immich::Asset>(body.clone()).is_ok();
            let mut trace = json!({"api":"assetMetadata","status":status,"decode":decode,"stackShape":stack_shape(body),"searchCandidate":source.is_some(),"selectedTarget":selected_target,"purpose":request.ordinary_content_authorization.as_ref().map(|a| format!("{:?}",a.purpose))});
            if let Some(source) = source {
                trace["searchStackShape"] = json!(stack_shape(source));
                for field in [
                    "id",
                    "ownerId",
                    "checksum",
                    "updatedAt",
                    "visibility",
                    "type",
                    "livePhotoVideoId",
                ] {
                    trace[format!("{field}Match")] =
                        json!(source.get(field).is_some() && source.get(field) == body.get(field));
                }
                let parse_revision = |asset: &Value| {
                    asset["updatedAt"]
                        .as_str()
                        .and_then(|revision| chrono::DateTime::parse_from_rfc3339(revision).ok())
                };
                let search_revision = parse_revision(source);
                let fresh_revision = parse_revision(body);
                trace["searchRevisionParsed"] = json!(search_revision.is_some());
                trace["freshRevisionParsed"] = json!(fresh_revision.is_some());
                trace["updatedAtInstantMatch"] = json!(
                    search_revision
                        .zip(fresh_revision)
                        .is_some_and(|(search, fresh)| search == fresh)
                );
                trace["notTrashed"] = json!(body["isTrashed"] == false);
            }
            self.trace.push(trace);
        }
    }
}
#[test]
fn selected_hydration_diagnostics_never_borrow_unrelated_or_previous_scan_races()
-> Result<(), String> {
    let selected = "11111111-1111-4111-8111-111111111111";
    let unrelated = "22222222-2222-4222-8222-222222222222";
    let revision = "2026-10-15T00:00:00Z";
    let mut target = json!({
        "id":selected,"ownerId":"fixture-owner","type":"VIDEO",
        "originalFileName":"fixture.mp4","checksum":"fixture-checksum",
        "fileCreatedAt":revision,"fileModifiedAt":revision,"updatedAt":revision,
        "isFavorite":false,"isOffline":false,"isTrashed":false,"visibility":"timeline",
        "libraryId":null,"livePhotoVideoId":null
    });
    let mut other = target.clone();
    other["id"] = json!(unrelated);
    let mut diagnostics = ScanDiagnostics {
        selected_target: selected.into(),
        ..ScanDiagnostics::default()
    };
    diagnostics.observe(
        &diagnostic_request("search/metadata", "POST")?,
        &Ok(json!({"status":200,"body":{"assets":{"items":[target.clone(),other.clone()]}}})),
    );
    let start = diagnostics.trace.len();
    target["stack"] = Value::Null;
    other["stack"] = Value::Null;
    diagnostics.observe(
        &diagnostic_request(&format!("assets/{selected}"), "GET")?,
        &Ok(json!({"status":200,"body":target})),
    );
    other["updatedAt"] = json!("2026-10-15T00:00:01Z");
    diagnostics.observe(
        &diagnostic_request(&format!("assets/{unrelated}"), "GET")?,
        &Ok(json!({"status":200,"body":other})),
    );
    assert_eq!(
        diagnostics.trace.last().ok_or("unrelated trace")?["updatedAtInstantMatch"],
        false
    );
    let selected_trace = diagnostics
        .selected_hydration_since(start)
        .ok_or("selected trace")?;
    assert_eq!(selected_trace["updatedAtInstantMatch"], true);
    assert_eq!(selected_trace["decode"], true);
    assert_eq!(selected_trace["selectedTarget"], true);
    let new_scan = diagnostics.trace.len();
    diagnostics.observe(
        &diagnostic_request(&format!("assets/{unrelated}"), "GET")?,
        &Ok(json!({"status":200,"body":other})),
    );
    assert!(diagnostics.selected_hydration_since(new_scan).is_none());
    target["updatedAt"] = json!("2026-10-15T00:00:01Z");
    diagnostics.observe(
        &diagnostic_request(&format!("assets/{selected}"), "GET")?,
        &Ok(json!({"status":200,"body":target})),
    );
    other["updatedAt"] = json!(revision);
    diagnostics.observe(
        &diagnostic_request(&format!("assets/{unrelated}"), "GET")?,
        &Ok(json!({"status":200,"body":other})),
    );
    assert_eq!(
        diagnostics.trace.last().ok_or("unrelated trace")?["updatedAtInstantMatch"],
        true
    );
    let selected_trace = diagnostics
        .selected_hydration_since(new_scan)
        .ok_or("new selected trace")?;
    assert_eq!(selected_trace["updatedAtInstantMatch"], false);
    diagnostics.observe(
        &diagnostic_request(&format!("assets/{selected}"), "GET")?,
        &Err("synthetic transport failure".into()),
    );
    let failed = diagnostics
        .selected_hydration_since(new_scan)
        .ok_or("selected transport failure")?;
    assert_eq!(failed["transportOk"], false);
    assert!(failed["updatedAtInstantMatch"].is_null());
    let safe = serde_json::to_string(&diagnostics.trace).map_err(|_| "safe trace")?;
    for private in [
        selected,
        unrelated,
        revision,
        "2026-10-15T00:00:01Z",
        "fixture.mp4",
        "fixture-checksum",
    ] {
        assert!(!safe.contains(private));
    }
    Ok(())
}
fn diagnostic_request(path: &str, method: &str) -> Result<immich::HttpRequest, String> {
    serde_json::from_value(json!({
        "url":format!("http://fixture.invalid/api/{path}"),"method":method,
        "headers":{},"body":null,"fields":{},"files":[],"downloadPath":null
    }))
    .map_err(|_| "diagnostic request".into())
}

fn stack_shape(asset: &Value) -> &'static str {
    match asset.get("stack") {
        None => "absent",
        Some(Value::Null) => "null",
        Some(Value::Object(_)) => "object",
        Some(_) => "other",
    }
}
struct ArchiveShell<'a> {
    agent: &'a ureq::Agent,
    directory: &'a Path,
    writes: usize,
    confirmations: usize,
    auth_requests: usize,
    diagnostics: ScanDiagnostics,
    selected_id: String,
    child_reads: usize,
    forbidden_child: Option<String>,
    media: FixtureMedia,
}
impl ArchiveShell<'_> {
    fn run(&mut self, core: &Core<Suwop>, event: Event) -> Result<(), String> {
        let capture_key = match &event {
            Event::PrepareImmichArchive { key, .. } => Some(key.clone()),
            _ => None,
        };
        let before_capture = (self.confirmations, self.writes);
        let disk_before_capture = capture_key
            .as_ref()
            .map(|_| std::fs::read(self.directory.join("state.json")))
            .transpose()
            .map_err(|e| e.to_string())?;
        let mut effects = core.process_event(event);
        if let Some(selected) = capture_key {
            for effect in &effects {
                let Effect::Io(request) = effect;
                assert!(
                    matches!(&request.operation, ShellOperation::CapturePrivateMediaKey { key, .. } if key == &selected)
                );
            }
            assert_eq!((self.confirmations, self.writes), before_capture);
        }
        if let Some(before) = disk_before_capture {
            assert_eq!(
                std::fs::read(self.directory.join("state.json")).map_err(|e| e.to_string())?,
                before
            );
        }
        while !effects.is_empty() {
            let Effect::Io(mut effect) = effects.remove(0);
            let result = self.respond(core, &effect.operation);
            effects.extend(
                core.resolve(&mut effect, live_response(result))
                    .map_err(|_| "resolve")?,
            );
        }
        if let Some(error) = core.view().error {
            return Err(error);
        }
        Ok(())
    }
    fn respond(&mut self, core: &Core<Suwop>, op: &ShellOperation) -> Result<Value, String> {
        match op {
            ShellOperation::Http(request) => {
                if request.url.contains("/auth/") {
                    self.auth_requests += 1;
                    return Err("ordinary operation attempted authentication".into());
                }
                if self
                    .forbidden_child
                    .as_ref()
                    .is_some_and(|id| request.method == "GET" && request.url.contains(id))
                {
                    self.child_reads += 1;
                    return Err("product requested an unselected resource".into());
                }
                if request.method == "PUT" {
                    assert!(request.immich_archive_authorization.is_some());
                    assert_eq!(
                        request.url.rsplit('/').next(),
                        Some(self.selected_id.as_str())
                    );
                }
                if let Some(permit) = &request.immich_archive_authorization {
                    assert_eq!(request.url, permit.url);
                    assert_eq!(request.method, "PUT");
                    assert!(
                        request
                            .url
                            .ends_with(&format!("/assets/{}", permit.key.asset_id))
                    );
                    assert_eq!(request.body, Some(json!({"visibility":permit.to})));
                    assert_eq!(
                        core.view().immich_archive_view.active_operation.as_ref(),
                        Some(permit)
                    );
                    assert!(
                        read_state(self.directory)?
                            .immich_visibility_operations
                            .iter()
                            .any(|o| o.id == permit.operation_id
                                && o.outcome
                                    == suwop_core::apple_visibility::VisibilityOutcome::Unknown)
                    );
                    self.writes += 1;
                }
                let response = execute(self.agent, request);
                self.diagnostics.observe(request, &response);
                response
            }
            ShellOperation::DrainCapturedPrivateMedia { capture_id, .. } => {
                // Explicit synthetic no-consumer receipt; not native JOIN acceptance.
                Ok(json!({"captureID":capture_id,"cancelledBeforeCapture":false}))
            }
            ShellOperation::CapturePrivateMediaKey { .. } => {
                // The actual Prepare key/order is checked at the dispatch boundary.
                // This server fixture has no native consumers; unit is not JOIN evidence.
                Ok(Value::Null)
            }
            ShellOperation::QuiesceImmichLockedMedia {
                owner: suwop_core::immich_locked::media::LockedMediaQuiescence::Live { pending },
                ..
            } => {
                if pending.is_some() {
                    return Err("unexpected native pair in ordinary fixture".into());
                }
                // Synthetic no-consumer ACK; not native JOIN acceptance.
                Ok(Value::Null)
            }
            ShellOperation::ConfirmImmichArchive { prompt } => {
                self.confirmations += 1;
                assert_ne!(prompt.from, prompt.to);
                assert!(
                    !serde_json::to_string(prompt)
                        .map_err(|_| "prompt")?
                        .contains("album")
                );
                Ok(json!(true))
            }
            ShellOperation::Persist(state) => {
                let path = self.directory.join("state.tmp");
                std::fs::write(&path, serde_json::to_vec(state).map_err(|_| "persist")?)
                    .map_err(|e| e.to_string())?;
                std::fs::rename(path, self.directory.join("state.json"))
                    .map_err(|e| e.to_string())?;
                Ok(Value::Null)
            }
            ShellOperation::ReadState => {
                serde_json::to_value(read_state(self.directory)?).map_err(|_| "read state".into())
            }
            ShellOperation::AppleScan { scope, .. } => {
                serde_json::to_value(full_snapshot(Provider::Apple, scope.clone(), now()?))
                    .map_err(|_| "scan".into())
            }
            ShellOperation::Wait { milliseconds } => {
                std::thread::sleep(Duration::from_millis(u64::from(*milliseconds)));
                Ok(Value::Null)
            }
            _ => Err("unexpected archive effect".into()),
        }
    }
}
fn setup(
    agent: &ureq::Agent,
    directory: &Path,
    media: FixtureMedia,
) -> Result<(Session, String, Vec<String>), String> {
    let address = std::env::var("SUWOP_IMMICH_URL").map_err(|_| "URL")?;
    let key = std::env::var("SUWOP_IMMICH_API_KEY").map_err(|_| "key")?;
    let directory = directory.to_path_buf();
    let mut command = Command::<Effect, Event>::new(move |ctx| async move {
        let result = if matches!(media, FixtureMedia::LinkedMotion) {
            super::live_graph::ordinary_linked_setup(&ctx, &address, &key, &directory).await
        } else {
            fixture(&ctx, &address, &key, &directory, media).await
        };
        let (session, status, error) = match result {
            Ok((session, id, albums)) => (
                Some(session),
                json!({"id":id,"albums":albums}).to_string(),
                None,
            ),
            Err(e) => (None, String::new(), Some(e)),
        };
        ctx.send_event(Event::Finished {
            state: SavedLibrary::default(),
            session,
            status,
            error,
            preview_to_select: None,
        });
    });
    let mut failed_http = None;
    loop {
        let effects = command.effects().collect::<Vec<_>>();
        if effects.is_empty() {
            break;
        }
        for Effect::Io(mut effect) in effects {
            let result = match &effect.operation {
                ShellOperation::Http(request) => {
                    let response = execute(agent, request);
                    if let Ok(value) = &response
                        && let Some(status) = value["status"].as_u64()
                        && !(200..300).contains(&status)
                    {
                        let route = request
                            .url
                            .split("/api/")
                            .nth(1)
                            .unwrap_or("unknown")
                            .split('?')
                            .next()
                            .unwrap_or("unknown");
                        failed_http =
                            Some(format!("fixture HTTP {} {route}: {status}", request.method));
                    }
                    response
                }
                ShellOperation::Wait { milliseconds } => {
                    std::thread::sleep(Duration::from_millis(u64::from(*milliseconds)));
                    Ok(Value::Null)
                }
                _ => Err("unexpected setup effect".into()),
            };
            effect
                .resolve(live_response(result))
                .map_err(|_| "setup resolve")?;
        }
    }
    let finished = command.events().last();
    if let Some(Event::Finished {
        error: Some(error), ..
    }) = &finished
    {
        return Err(failed_http.unwrap_or_else(|| error.clone()));
    }
    let Some(Event::Finished {
        session: Some(session),
        status,
        error: None,
        ..
    }) = finished
    else {
        return Err(failed_http
            .unwrap_or_else(|| "PIN-unset fixture setup failed without HTTP error".into()));
    };
    let value: Value = serde_json::from_str(&status).map_err(|_| "setup decode")?;
    Ok((
        session,
        value["id"].as_str().ok_or("setup id")?.into(),
        serde_json::from_value(value["albums"].clone()).map_err(|_| "setup albums")?,
    ))
}
async fn pin_unset_session(
    ctx: &Context,
    admin: &Session,
    suffix: &str,
) -> Result<Session, String> {
    let email = format!("archive-{}-{suffix}@example.invalid", std::process::id());
    let password = "ArchiveFixtureOnly123!";
    let _: Value = admin
        .json(
            ctx,
            "admin/users",
            "POST",
            Some(json!({"email":email,"password":password,"name":"Archive fixture"})),
        )
        .await?;
    let mut login = admin.request(
        "auth/login",
        "POST",
        Some(json!({"email":email,"password":password})),
    );
    login.headers.remove("x-api-key");
    let response: HttpResponse = suwop_core::app::io(ctx, ShellOperation::Http(login)).await?;
    immich::check_status(response.status)?;
    let token = response.body["accessToken"].as_str().ok_or("setup token")?;
    let mut request = admin.request("auth/status", "GET", None);
    request.headers.remove("x-api-key");
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {token}"));
    let status: HttpResponse =
        suwop_core::app::io(ctx, ShellOperation::Http(request.clone())).await?;
    immich::check_status(status.status)?;
    assert_eq!(status.body["pinCode"], false);
    request.url = format!("{}/api-keys", admin.endpoint);
    request.method = "POST".into();
    request.body = Some(json!({"name":"Archive fixture","permissions":["all"]}));
    let response: HttpResponse =
        suwop_core::app::io(ctx, ShellOperation::Http(request.clone())).await?;
    immich::check_status(response.status)?;
    let key = response.body["secret"]
        .as_str()
        .ok_or("setup API key")?
        .to_owned();
    request.url = format!("{}/auth/logout", admin.endpoint);
    request.body = None;
    let logout: HttpResponse = suwop_core::app::io(ctx, ShellOperation::Http(request)).await?;
    immich::check_status(logout.status)?;
    immich::connect(ctx, &admin.endpoint, &key, true).await
}
async fn fixture(
    ctx: &Context,
    address: &str,
    key: &str,
    directory: &Path,
    media: FixtureMedia,
) -> Result<(Session, String, Vec<String>), String> {
    let admin = immich::connect(ctx, address, key, true)
        .await
        .map_err(|_| "fixture admin connect")?;
    let session = pin_unset_session(ctx, &admin, media.name())
        .await
        .map_err(|_| "fixture new user/session")?;
    if matches!(media, FixtureMedia::NativeMotion) {
        let (id, albums) = super::live_graph::native_motion_setup(ctx, &session, directory).await?;
        return Ok((session, id, albums));
    }
    if matches!(
        media,
        FixtureMedia::LinkedParent | FixtureMedia::NativeParent
    ) {
        let (id, albums) = if matches!(media, FixtureMedia::NativeParent) {
            super::live_graph::ordinary_native_parent_setup(ctx, &session, directory).await?
        } else {
            super::live_graph::ordinary_parent_setup(ctx, &session, directory).await?
        };
        return Ok((session, id, albums));
    }
    let bytes = media.bytes()?;
    let path = directory.join(media.name());
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    let resource = PhotoResource {
        id: "ordinary".into(),
        name: media.name().into(),
        role: media.role(),
        sha1: None,
        bytes: Some(bytes.len() as u64),
    };
    let file = TransferFile {
        resource: resource.clone(),
        path: path.to_string_lossy().into_owned(),
        signature: FileSignature {
            sha256: {
                use sha2::Digest;
                suwop_core::domain::hex(&sha2::Sha256::digest(&bytes))
            },
            bytes: bytes.len() as u64,
        },
    };
    let metadata = fixture_metadata(resource, 0, 1_780_000_000.0);
    let id = session
        .upload(ctx, &file, &metadata, now()?, None)
        .await
        .map_err(|_| "fixture upload")?;
    let mut albums = vec![];
    for title in ["Archive owned first", "Archive owned second"] {
        let album = session
            .create_album(ctx, title)
            .await
            .map_err(|_| "fixture create album")?;
        session
            .change_album_members(ctx, &album.id, std::slice::from_ref(&id), true)
            .await
            .map_err(|_| "fixture album members")?;
        albums.push(album.id);
    }
    Ok((session, id, albums))
}
fn verify_preserved(
    agent: &ureq::Agent,
    session: &Session,
    key: &AssetKey,
    albums: &[String],
    directory: &Path,
    media: FixtureMedia,
) -> Result<(), String> {
    let response: HttpResponse = serde_json::from_value(execute(
        agent,
        &session.request(&format!("albums?assetId={}", key.asset_id), "GET", None),
    )?)
    .map_err(|_| "albums")?;
    immich::check_status(response.status)?;
    for album in albums {
        assert!(
            response
                .body
                .as_array()
                .ok_or("album memberships")?
                .iter()
                .any(|a| a["id"].as_str() == Some(album))
        );
    }
    let mut request = session.request(
        &format!("assets/{}/original?edited=false", key.asset_id),
        "GET",
        None,
    );
    let path = directory.join("readback.png");
    request.download_path = Some(path.to_string_lossy().into_owned());
    let response: HttpResponse =
        serde_json::from_value(execute(agent, &request)?).map_err(|_| "original")?;
    immich::check_status(response.status)?;
    assert_eq!(
        std::fs::read(path).map_err(|e| e.to_string())?,
        media.bytes()?
    );
    Ok(())
}

fn activate_archive(shell: &mut ArchiveShell<'_>, core: &Core<Suwop>) -> Result<(), String> {
    shell.run(
        core,
        Event::SceneChanged {
            subsystem: suwop_core::app::SceneSubsystem::ImmichArchive,
            scene_id: SCENE.into(),
            phase: ProtectionScenePhase::Active,
        },
    )?;
    shell.run(
        core,
        Event::OpenImmichArchive {
            scene_id: SCENE.into(),
        },
    )
}

fn native_controls(
    agent: &ureq::Agent,
    session: &Session,
    directory: &Path,
    media: FixtureMedia,
    stage: &str,
) -> Result<(), String> {
    if matches!(media, FixtureMedia::LinkedMotion) {
        super::live_graph::ordinary_linked_controls(agent, session, directory)?;
    }
    if matches!(media, FixtureMedia::NativeMotion) {
        super::live_graph::native_motion_controls(agent, session, directory, stage)?;
    }
    if matches!(
        media,
        FixtureMedia::LinkedParent | FixtureMedia::NativeParent
    ) {
        super::live_graph::ordinary_parent_controls(agent, session, directory, stage)?;
    }
    Ok(())
}
