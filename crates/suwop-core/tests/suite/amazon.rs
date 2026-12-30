use super::common::TestCore;
use serde_json::{Value, json};
use suwop_core::{
    amazon::{Connection, Node, UploadRecord, UploadRecordPhase, admit_url, formats},
    app::{CatalogFixture, Effect, Event, ShellOperation, ShellResponse, TestApp, TestLibrary},
    domain::{
        AppleVisibility, AssetKey, FileSignature, LibrarySnapshot, Presence, Provider,
        ResourceRole, ScanAccess, StoredAsset, TransferBundle, TransferFile, TransferIntent,
        TransferPhase, TransferReceipt,
    },
    protection::PersistentProtectedEntry,
};
use suwop_repository::journal::JournalFamily;

const SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
const SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const MD5: &str = "900150983cd24fb0d6963f7d28e17f72";

fn connection() -> Result<Connection, String> {
    let mut connection = Connection::provisional("credential")?;
    connection.owner_id = "owner".into();
    connection.scope = "amazon.co.jp|owner".into();
    connection.root_id = "root".into();
    Ok(connection)
}
fn node(favorite: bool) -> Value {
    json!({"id":"photo","name":"photo.jpg","ownerId":"owner","modifiedDate":"2026-10-23T00:00:00Z",
        "status":"AVAILABLE","contentProperties":{"size":3,"md5":MD5,"contentType":"image/jpeg"},
        "settings":{"favorite":favorite}})
}
fn source(name: &str) -> Result<StoredAsset, String> {
    let mut asset = serde_json::from_value::<Node>(node(false))
        .map_err(|e| e.to_string())?
        .record(&connection()?);
    asset.key = AssetKey {
        provider: Provider::Apple,
        scope: "apple".into(),
        asset_id: "source".into(),
    };
    asset.name = name.into();
    asset.apple_visibility = AppleVisibility::Visible;
    asset.deletion_blockers.clear();
    asset.resources[0].name = name.into();
    asset.resources[0].sha1 = Some(SHA1.into());
    Ok(asset)
}
fn twin() -> Result<StoredAsset, String> {
    let mut asset = source("photo.jpg")?;
    asset.key.asset_id = "twin".into();
    Ok(asset)
}
fn state(name: &str) -> Result<CatalogFixture, String> {
    let asset = source(name)?;
    Ok(CatalogFixture {
        schema_version: suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        amazon_connection: Some(connection()?),
        amazon_connections: vec![connection()?],
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: vec![asset],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        }],
        ..CatalogFixture::default()
    })
}
fn core_from(state: CatalogFixture) -> TestCore {
    TestCore::new_with(
        TestApp,
        TestLibrary {
            state,
            model: suwop_core::app::Model {
                ready: true,
                ..suwop_core::app::Model::default()
            },
        },
    )
}
fn core(name: &str) -> Result<TestCore, String> {
    Ok(core_from(state(name)?))
}
/// A fully indexed (empty) Immich library, so only Amazon can prevent an
/// Apple-only presence claim.
fn with_indexed_immich(mut state: CatalogFixture) -> CatalogFixture {
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Immich,
        scope: "remote".into(),
        assets: vec![],
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
    });
    state
}
fn amazon_key() -> Result<AssetKey, String> {
    Ok(AssetKey {
        provider: Provider::Amazon,
        scope: connection()?.scope,
        asset_id: "photo".into(),
    })
}
fn amazon_snapshot(core: &TestCore) -> Option<LibrarySnapshot> {
    core.view()
        .state
        .snapshots
        .into_iter()
        .find(|s| s.provider == Provider::Amazon)
}
fn refresh_event() -> Event {
    Event::Refresh {
        permission: false,
        now: 2.0,
        time_zone: None,
    }
}
fn resolve_event() -> Event {
    Event::ResolveAmazonUploads {
        id: "reconcile".into(),
    }
}
/// A durable fence from an upload whose response was lost before this run.
fn fenced_core(apple: Option<StoredAsset>, protect_destination: bool) -> Result<TestCore, String> {
    let mut state = state("photo.jpg")?;
    state.snapshots[0].assets = apple.into_iter().collect();
    let signature = FileSignature {
        sha256: SHA256.into(),
        bytes: 3,
    };
    state.receipts.push(TransferReceipt {
        id: "copy".into(),
        created_at: 1.0,
        phase: TransferPhase::Copying,
        intent: TransferIntent::Copy,
        source: vec![source("photo.jpg")?],
        destination: vec![],
        destination_provider: Provider::Amazon,
        destination_scope: connection()?.scope,
        signatures: [signature.clone()].into(),
    });
    state.amazon_uploads.push(UploadRecord {
        receipt_id: "copy".into(),
        scope: connection()?.scope,
        name: "photo.jpg".into(),
        signature,
        md5: MD5.into(),
        node_id: None,
        verified: false,
    });
    if protect_destination {
        state.protected_entries.push(PersistentProtectedEntry {
            id: "entry".into(),
            key: amazon_key()?,
        });
    }
    Ok(core_from(state))
}

#[derive(Default, PartialEq, Eq)]
enum Fault {
    #[default]
    None,
    LostUpload,
    CorruptOriginal,
    CorruptSha256,
    Endpoint,
    Journal,
    /// The native adapter proves the upload task never resumed.
    Unsent,
    /// The upload task resumed and the server answered with this status.
    Status(u16),
    /// The upload task resumed, but the native evidence is inconsistent.
    MalformedSubmission,
    /// HTTP 415, then saving the released record fails.
    ReleaseJournal,
    Connect,
    Persist,
    /// The save commits but its reply is lost.
    PersistReplyLost,
    Search,
    /// The upload succeeds, but every later metadata read of it fails.
    NodeRead,
    /// The upload succeeds with an ID that is not a valid Amazon node ID.
    InvalidId,
    /// Search reports a library beyond the unofficial listing cap.
    HugeLibrary,
}

#[derive(Default)]
struct Shell {
    saved: Option<CatalogFixture>,
    /// Upload effects observed, including those never handed to the network.
    attempts: usize,
    /// Upload tasks that actually resumed.
    posts: usize,
    patches: usize,
    favorite: bool,
    removed: Vec<String>,
    fault: Fault,
    /// Apple Photos inventory returned by a scan.
    apple: Vec<StoredAsset>,
    apple_exports: usize,
    searches: usize,
    pages: std::collections::VecDeque<Value>,
    downloads: usize,
    /// Method of every Amazon HTTP effect.
    methods: Vec<String>,
    /// Bump the access generation (a connection event) while a search is in flight.
    interrupt_search: bool,
    /// Whether the published view already held Amazon assets at each persist.
    amazon_visible_during_search: Vec<bool>,
    /// Export a second, independent asset with identical bytes and name.
    twins: bool,
    node_reads: usize,
    /// Authenticated owner per credential; unlisted credentials own `owner`.
    owners: std::collections::BTreeMap<String, String>,
    failed_accounts: std::collections::BTreeSet<String>,
    /// The status and the saved credential while the first page is requested.
    first_listing: Option<(String, Option<String>)>,
    requested_accounts: Vec<String>,
    uploaded_accounts: Vec<String>,
}
impl Shell {
    fn upload(&mut self, request: &suwop_core::amazon::Request) -> Result<Value, String> {
        self.attempts += 1;
        self.uploaded_accounts.push(request.credential_id.clone());
        let saved = self.saved.as_ref().ok_or("missing saved journal")?;
        assert!(saved.amazon_uploads.iter().any(|r| !r.verified));
        let url = url::Url::parse(&request.http.url).map_err(|e| e.to_string())?;
        assert_eq!(request.http.method, "POST");
        assert_eq!(url.host_str(), Some("upload-photos.amazon.co.jp"));
        assert_eq!(request.http.files.len(), 1);
        if self.fault == Fault::Unsent {
            return Ok(json!({"submitted":false,"failure":"permit refused"}));
        }
        self.posts += 1;
        match self.fault {
            Fault::LostUpload => Err("upload response lost".into()),
            Fault::Status(status) => {
                Ok(json!({"submitted":true,"response":{"status":status,"body":null}}))
            }
            Fault::ReleaseJournal => {
                Ok(json!({"submitted":true,"response":{"status":415,"body":null}}))
            }
            Fault::MalformedSubmission => Ok(json!({"submitted":true})),
            Fault::InvalidId => {
                Ok(json!({"submitted":true,"response":{"status":201,"body":{"id":"../photo"}}}))
            }
            _ => Ok(json!({"submitted":true,"response":{"status":201,"body":{"id":"photo"}}})),
        }
    }

    fn handle(&mut self, operation: ShellOperation) -> Result<Value, String> {
        match operation {
            ShellOperation::Workspace { .. } => Ok(json!("/test/work")),
            ShellOperation::Cleanup { .. } => Ok(Value::Null),
            ShellOperation::RemoveAmazonCredential { account } => {
                self.removed.push(account);
                Ok(Value::Null)
            }
            ShellOperation::AmazonUpload { request } => self.upload(&request),
            ShellOperation::AppleScanOpen { scope, .. } => serde_json::to_value(LibrarySnapshot {
                provider: Provider::Apple,
                scope,
                assets: self.apple.clone(),
                access: ScanAccess::Full,
                scanned_at: Some(2.0),
            })
            .map_err(|e| e.to_string()),
            ShellOperation::AppleExport { .. } => {
                self.apple_exports += 1;
                let mut assets = vec![source("photo.jpg")?];
                if self.twins {
                    assets.push(twin()?);
                }
                let files = assets
                    .iter()
                    .map(|asset| TransferFile {
                        resource: asset.resources[0].clone(),
                        path: "/test/source".into(),
                        signature: FileSignature {
                            sha256: SHA256.into(),
                            bytes: 3,
                        },
                    })
                    .collect();
                serde_json::to_value(TransferBundle { files, assets }).map_err(|e| e.to_string())
            }
            ShellOperation::AmazonHashFile { .. } => Ok(
                json!({"sha1":SHA1,"md5":if self.fault == Fault::CorruptOriginal {"00000000000000000000000000000000"}else{MD5},"signature":{"sha256": if self.fault == Fault::CorruptSha256 && self.posts > 0 { "0000000000000000000000000000000000000000000000000000000000000000" } else { SHA256 },"bytes":3}}),
            ),
            ShellOperation::AmazonHttp { request } => self.amazon_http(&request),
            _ => Err("unexpected native effect".into()),
        }
    }
    fn amazon_http(&mut self, request: &suwop_core::amazon::Request) -> Result<Value, String> {
        self.requested_accounts.push(request.credential_id.clone());
        let owner = self
            .owners
            .get(&request.credential_id)
            .cloned()
            .unwrap_or_else(|| "owner".into());
        let account_node = |favorite| {
            let mut value = node(favorite);
            value["ownerId"] = json!(owner);
            value
        };
        if self.failed_accounts.contains(&request.credential_id) {
            return Ok(json!({"status":401,"body":null}));
        }
        let url = url::Url::parse(&request.http.url).map_err(|e| e.to_string())?;
        // Uploads must use the typed AmazonUpload effect.
        assert_ne!(request.http.method, "POST");
        self.methods.push(request.http.method.clone());
        match url.path() {
            "/drive/v1/search" => self.searches += 1,
            "/drive/v1/nodes/photo/contentRedirection" => self.downloads += 1,
            "/drive/v1/nodes/photo" => self.node_reads += 1,
            _ => {}
        }
        let failing = match self.fault {
            Fault::Connect => (url.path() == "/drive/v1/nodes").then_some(401),
            Fault::Search => (url.path() == "/drive/v1/search").then_some(401),
            Fault::NodeRead => {
                (self.posts > 0 && url.path() == "/drive/v1/nodes/photo").then_some(503)
            }
            _ => None,
        };
        if let Some(status) = failing {
            return Ok(json!({"status":status,"body":null}));
        }
        if request.http.method == "PATCH" {
            self.patches += 1;
            self.favorite = request
                .http
                .body
                .as_ref()
                .and_then(|body| body["settings"]["favorite"].as_bool())
                .ok_or("missing favorite")?;
            return Ok(json!({"status":200,"body":account_node(self.favorite)}));
        }
        let body = match (url.path(), request.http.download_byte_limit) {
            ("/drive/v1/account/endpoint", None) => {
                json!({"uploadServiceUrl":if self.fault == Fault::Endpoint {"https://upload-photos.amazon.co.jp.evil.test/"} else {"https://upload-photos.amazon.co.jp/"}})
            }
            ("/drive/v1/nodes", None) => json!({"data":[{"ownerId":owner,"id":"root"}]}),
            ("/drive/v1/search", None) => self.pages.pop_front().unwrap_or_else(|| {
                json!({
                    "count": if self.fault == Fault::HugeLibrary { 20_000 } else { 1 },
                    "data": [account_node(self.favorite)],
                })
            }),
            ("/drive/v1/nodes/photo", None) => account_node(self.favorite),
            ("/drive/v1/nodes/photo/contentRedirection", Some(3)) => Value::Null,
            _ => return Err("unexpected Amazon route".into()),
        };
        Ok(json!({"status":200,"body":body,"path":request.http.download_path}))
    }
    fn watch_listing(&mut self, core: &TestCore) {
        self.amazon_visible_during_search
            .push(amazon_snapshot(core).is_some_and(|s| !s.assets.is_empty()));
        let view = core.view();
        self.first_listing.get_or_insert((
            view.status,
            view.state.amazon_connection.map(|c| c.credential_id),
        ));
    }
    fn run(&mut self, core: &TestCore, event: Event) -> Result<(), String> {
        match self.fault {
            Fault::Journal => core.reject(JournalFamily::Amazon, 1),
            Fault::ReleaseJournal => core.reject(JournalFamily::Amazon, 2),
            _ => {}
        }
        let revision = || {
            core.catalog
                .read(|tx| Ok(tx.kv::<()>("connection.revision")?.map(|r| r.rev)))
                .map_err(|e| e.to_string())
        };
        let previous = revision()?;
        if matches!(self.fault, Fault::Persist | Fault::PersistReplyLost) {
            use suwop_repository::{CommitError, StoreError};
            core.catalog
                .fail_commit(
                    1,
                    if self.fault == Fault::Persist {
                        CommitError::Rejected(StoreError::Storage)
                    } else {
                        CommitError::Unknown(StoreError::Storage)
                    },
                )
                .map_err(|e| e.to_string())?;
        }
        let mut effects = core.process_event(event);
        let mut count = 0;
        loop {
            for snapshot in core.commits() {
                self.saved = Some(snapshot);
            }
            if effects.is_empty() {
                if previous != revision()? || self.saved.is_some() {
                    let mut saved = self.saved.take().unwrap_or_else(|| CatalogFixture {
                        snapshots: core.view().state.snapshots,
                        ..Default::default()
                    });
                    let roster = core
                        .catalog
                        .read(|tx| {
                            let rows = tx.connections::<CatalogFixture>()?;
                            Ok((rows.amazon_connection, rows.amazon_connections))
                        })
                        .map_err(|e| e.to_string())?;
                    saved.amazon_connection = roster.0;
                    saved.amazon_connections = roster.1;
                    self.saved = Some(saved);
                }
                break;
            }
            count += 1;
            if count > 100 {
                return Err("effect loop".into());
            }
            let Effect::Io(mut request) = effects.remove(0);
            if matches!(&request.operation, ShellOperation::AmazonHttp { request } if request.http.url.contains("/drive/v1/search"))
            {
                self.watch_listing(core);
            }
            match &request.operation {
                ShellOperation::AmazonUpload { .. } => {
                    core.require_stage::<UploadRecord>(|r| {
                        r.phase() == UploadRecordPhase::Submitting
                    });
                    let record = self
                        .saved
                        .as_ref()
                        .and_then(|s| s.amazon_uploads.iter().find(|r| !r.verified))
                        .ok_or("upload")?;
                    assert_eq!(
                        core.receipt(&record.receipt_id)?.phase,
                        TransferPhase::Copying
                    );
                }
                ShellOperation::AmazonHttp { request }
                    if self.interrupt_search && request.http.url.contains("/drive/v1/search") =>
                {
                    self.interrupt_search = false;
                    // Ignored while busy, but it still invalidates the running workflow.
                    effects.extend(core.process_event(Event::DisconnectAmazon));
                }
                _ => {}
            }
            let response = match self.handle(request.operation.clone()) {
                Ok(value) => ShellResponse {
                    value: Some(value),
                    error: None,
                },
                Err(error) => ShellResponse {
                    value: None,
                    error: Some(error.into()),
                },
            };
            effects.extend(
                core.resolve(&mut request, response)
                    .map_err(|e| e.to_string())?,
            );
        }
        assert!(!core.view().busy);
        Ok(())
    }
}
fn copy_event() -> Result<Event, String> {
    copy_event_id("copy")
}
fn copy_event_id(id: &str) -> Result<Event, String> {
    Ok(Event::CopyTo {
        keys: vec![source("photo.jpg")?.key],
        destination: Provider::Amazon,
        intent: TransferIntent::Copy,
        id: id.into(),
        now: 1.0,
    })
}
fn configure_event(credential_id: &str) -> Event {
    Event::ConfigureAmazon {
        credential_id: credential_id.into(),
        now: 2.0,
    }
}
fn saved_credential(shell: &Shell) -> Option<&str> {
    shell
        .saved
        .as_ref()
        .and_then(|s| s.amazon_connection.as_ref())
        .map(|c| c.credential_id.as_str())
}

#[test]
fn restricted_protected_and_trashed_nodes_cannot_authorize_ordinary_reads() -> Result<(), String> {
    for (field, value) in [
        ("restricted", json!(true)),
        ("protectedFolder", json!(true)),
        ("status", json!("TRASH")),
    ] {
        let mut raw = node(false);
        raw[field] = value;
        let observed: Node = serde_json::from_value(raw).map_err(|error| error.to_string())?;
        assert!(observed.validate(&connection()?).is_err());
    }
    Ok(())
}

#[test]
fn an_unindexed_amazon_library_never_makes_an_apple_only_claim() -> Result<(), String> {
    let remote = serde_json::from_value::<Node>(node(false))
        .map_err(|error| error.to_string())?
        .record(&connection()?);
    let mut snapshots = vec![
        LibrarySnapshot {
            provider: Provider::Apple,
            scope: "apple".into(),
            assets: vec![source("photo.jpg")?],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        },
        LibrarySnapshot {
            provider: Provider::Immich,
            scope: "remote".into(),
            assets: vec![],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        },
        LibrarySnapshot {
            provider: Provider::Amazon,
            scope: connection()?.scope,
            assets: vec![remote],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        },
    ];
    let photos = suwop_core::domain::catalog(&snapshots, &[]);
    assert!(
        photos
            .iter()
            .all(|p| p.presence != suwop_core::domain::Presence::AppleOnly)
    );
    snapshots[2].access = ScanAccess::Unavailable;
    assert!(
        suwop_core::domain::catalog(&snapshots, &[])
            .iter()
            .all(|p| p.presence == suwop_core::domain::Presence::Unverified)
    );
    Ok(())
}

#[test]
fn japan_endpoints_restrict_methods_and_do_not_authorize_cdn_cookies() -> Result<(), String> {
    assert!(admit_url(
        "https://www.amazon.co.jp/drive/v1/search",
        "GET"
    )?);
    assert!(admit_url(
        "https://upload-photos.amazon.co.jp/v2/upload",
        "POST"
    )?);
    assert!(!admit_url(
        "https://a.cloudfront.net/content?signature=secret",
        "GET"
    )?);
    for url in [
        "http://www.amazon.co.jp/drive/v1/search",
        "https://www.amazon.com/drive/v1/search",
        "https://www.amazon.co.jp.evil.test/drive/v1/search",
        "https://user@www.amazon.co.jp/drive/v1/search",
    ] {
        assert!(admit_url(url, "GET").is_err());
    }
    assert!(admit_url("https://www.amazon.co.jp/drive/v1/nodes/photo", "DELETE").is_err());
    assert!(admit_url("https://content-fe.drive.amazonaws.com/v2/upload", "POST").is_err());
    Ok(())
}

#[test]
fn upload_target_requires_the_account_advertised_japan_service() -> Result<(), String> {
    for raw in [
        "https://upload-photos.amazon.co.jp/",
        "https://upload-photos.amazon.co.jp/v2/upload",
    ] {
        let url = suwop_core::amazon::upload_target(&json!({"uploadServiceUrl":raw}))?;
        assert_eq!(url.as_str(), "https://upload-photos.amazon.co.jp/v2/upload");
    }
    assert!(
        suwop_core::amazon::upload_target(
            &json!({"contentUrl":"https://content-jp.drive.amazonaws.com/"})
        )
        .is_err()
    );
    for raw in [
        "http://upload-photos.amazon.co.jp/",
        "https://upload-photos.amazon.co.jp.evil.test/",
        "https://content-fe.drive.amazonaws.com/",
        "https://content-jp.drive.amazonaws.com/",
        "https://upload-photos.amazon.co.jp:444/",
        "https://user@upload-photos.amazon.co.jp/",
        "https://upload-photos.amazon.co.jp/?token=secret",
        "https://upload-photos.amazon.co.jp/#fragment",
        "https://upload-photos.amazon.co.jp/unknown",
    ] {
        assert!(suwop_core::amazon::upload_target(&json!({"uploadServiceUrl":raw})).is_err());
    }
    Ok(())
}

#[test]
fn unexpected_upload_service_stops_before_intent_or_post() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::Endpoint,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 0);
    assert_eq!(
        core.view().state.amazon_uploads,
        [] as [suwop_core::amazon::UploadRecord; 0]
    );
    assert!(
        core.view()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("アップロード先"))
    );
    Ok(())
}

#[test]
fn unsupported_formats_and_names_preserve_originals() -> Result<(), String> {
    for name in [
        "photo.xmp",
        "photo.pdf",
        "photo.svg",
        "photo.txt",
        "CON.jpg",
        "bad?.jpg",
        "photo.jpg ",
    ] {
        let resource = source(name)?.resources.remove(0);
        let error = formats::check_resource(&resource)
            .err()
            .ok_or("expected unsupported file")?;
        assert!(error.contains("Apple PhotosまたはImmich"));
        assert!(error.contains("原本は残します"));
    }
    for name in ["photo.jpg", "photo.heic", "photo.dng", "photo.cr3"] {
        formats::check_resource(&source(name)?.resources[0])?;
    }
    let mut live = source("motion.mov")?.resources.remove(0);
    live.role = ResourceRole::LiveVideo;
    assert!(formats::check_resource(&live).is_err());
    Ok(())
}

#[test]
fn unsupported_original_stops_before_any_upload() -> Result<(), String> {
    let core = core("photo.xmp")?;
    let mut shell = Shell::default();
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 0);
    assert!(
        core.view()
            .error
            .is_some_and(|e| e.contains("保存できない原本があります"))
    );
    Ok(())
}

#[test]
fn uploaded_original_requires_saved_journal_and_round_trip_sha256() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let state = shell.saved.ok_or("missing saved state")?;
    assert!(state.amazon_uploads[0].verified);
    assert_eq!(core.receipt("copy")?.phase, TransferPhase::Copied);
    assert_eq!(core.receipt("copy")?.destination_provider, Provider::Amazon);
    Ok(())
}

#[test]
fn failed_journal_prevents_remote_write() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::Journal,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.attempts, 0);
    assert!(core.view().error.is_some());
    // The unsaved intent is not kept in memory, so it cannot become a phantom fence.
    assert_eq!(
        core.view().state.amazon_uploads,
        [] as [suwop_core::amazon::UploadRecord; 0]
    );
    shell.fault = Fault::None;
    shell.run(&core, copy_event_id("next")?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    Ok(())
}

#[test]
fn explicit_rejection_releases_only_its_fence_and_the_next_copy_can_upload() -> Result<(), String> {
    for status in [400, 413, 415] {
        let core = core("photo.jpg")?;
        let mut shell = Shell {
            fault: Fault::Status(status),
            ..Shell::default()
        };
        shell.run(&core, copy_event()?)?;
        assert_eq!(shell.posts, 1);
        assert!(
            core.view()
                .error
                .is_some_and(|e| e.contains("Apple PhotosまたはImmich"))
        );
        let saved = shell.saved.as_ref().ok_or("missing saved state")?;
        assert_eq!(
            saved.amazon_uploads,
            [] as [suwop_core::amazon::UploadRecord; 0]
        );
        assert_ne!(core.receipt("copy")?.phase, TransferPhase::Copied);
        shell.fault = Fault::None;
        shell.run(&core, copy_event_id("next")?)?;
        assert_eq!(shell.posts, 2);
        assert!(core.view().error.is_none(), "{:?}", core.view().error);
        let saved = shell.saved.as_ref().ok_or("missing saved state")?;
        assert_eq!(saved.amazon_uploads.len(), 1);
        assert!(saved.amazon_uploads[0].verified);
    }
    Ok(())
}

#[test]
fn refused_native_submission_is_not_a_post_and_leaves_no_fence() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::Unsent,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!((shell.attempts, shell.posts), (1, 0));
    assert!(core.view().error.is_some_and(|e| e.contains("送信する前")));
    let saved = shell.saved.as_ref().ok_or("missing saved state")?;
    assert_eq!(
        saved.amazon_uploads,
        [] as [suwop_core::amazon::UploadRecord; 0]
    );
    shell.fault = Fault::None;
    shell.run(&core, copy_event_id("next")?)?;
    assert_eq!((shell.attempts, shell.posts), (2, 1));
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    Ok(())
}

#[test]
fn outcomes_after_submission_remain_fenced_and_are_never_resent() -> Result<(), String> {
    for fault in [
        Fault::LostUpload,
        Fault::Status(500),
        Fault::Status(409),
        Fault::Status(429),
        Fault::Status(201),
        Fault::MalformedSubmission,
    ] {
        let core = core("photo.jpg")?;
        let mut shell = Shell {
            fault,
            ..Shell::default()
        };
        shell.run(&core, copy_event()?)?;
        assert_eq!(shell.posts, 1);
        assert!(core.view().error.is_some());
        assert!(
            shell
                .saved
                .as_ref()
                .is_some_and(|s| s.amazon_uploads.len() == 1 && !s.amazon_uploads[0].verified)
        );
        shell.fault = Fault::None;
        shell.run(&core, copy_event_id("next")?)?;
        assert_eq!((shell.attempts, shell.posts), (1, 1));
        assert!(core.view().error.is_some_and(|e| e.contains("未確定")));
    }
    Ok(())
}

#[test]
fn unsaved_release_of_a_rejected_upload_keeps_the_fence() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::ReleaseJournal,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_some_and(|e| e.contains("操作記録")));
    // Memory matches the durable journal, which still holds the pre-POST record.
    assert_eq!(core.view().state.amazon_uploads.len(), 1);
    assert!(
        shell
            .saved
            .as_ref()
            .is_some_and(|s| s.amazon_uploads.iter().any(|r| !r.verified))
    );
    shell.fault = Fault::None;
    shell.run(&core, copy_event_id("next")?)?;
    assert_eq!((shell.attempts, shell.posts), (1, 1));
    assert!(core.view().error.is_some_and(|e| e.contains("未確定")));
    Ok(())
}

#[test]
fn connection_failure_cleans_provisional_but_persist_failure_preserves_credentials()
-> Result<(), String> {
    for fault in [Fault::Connect, Fault::Persist, Fault::PersistReplyLost] {
        let core = core("photo.jpg")?;
        let mut shell = Shell {
            fault,
            ..Shell::default()
        };
        shell.run(&core, configure_event("fresh"))?;
        assert!(core.view().error.is_some());
        if shell.fault == Fault::Connect {
            assert_eq!(shell.removed, ["fresh"]);
        } else {
            assert_eq!(shell.removed, [] as [String; 0]);
            if shell.fault == Fault::PersistReplyLost {
                assert_eq!(saved_credential(&shell), Some("fresh"));
            }
        }
        assert_eq!(
            core.view()
                .state
                .amazon_connection
                .map(|c| c.credential_id)
                .as_deref(),
            Some("credential")
        );
    }
    Ok(())
}

#[test]
fn a_saved_connection_is_told_before_its_photos_are_listed() -> Result<(), String> {
    let saved = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(&saved, configure_event("fresh"))?;
    assert_eq!(
        shell.first_listing,
        Some(("接続を保存しました。".into(), Some("fresh".into())))
    );
    let unsaved = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::Persist,
        ..Shell::default()
    };
    shell.run(&unsaved, configure_event("fresh"))?;
    assert_eq!(shell.first_listing, None);
    Ok(())
}

#[test]
fn failed_reconnection_never_removes_the_current_credential() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::Connect,
        ..Shell::default()
    };
    shell.run(&core, configure_event("credential"))?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.removed, [] as [String; 0]);
    Ok(())
}

#[test]
fn refresh_failure_after_adoption_keeps_the_new_credential() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::Search,
        ..Shell::default()
    };
    shell.run(&core, configure_event("fresh"))?;
    assert!(core.view().error.is_some());
    // Only the replaced connection's credential is removed.
    assert_eq!(shell.removed, ["credential"]);
    assert_eq!(saved_credential(&shell), Some("fresh"));
    Ok(())
}

#[test]
fn lost_upload_response_is_persisted_and_never_retried_automatically() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::LostUpload,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_some_and(|e| e.contains("未確定")));
    assert!(
        shell
            .saved
            .as_ref()
            .is_some_and(|s| s.amazon_uploads.iter().any(|r| !r.verified))
    );
    Ok(())
}

#[test]
fn lost_response_is_reconciled_by_reading_original_without_resending() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::LostUpload,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    shell.fault = Fault::None;
    shell.run(
        &core,
        Event::ResolveAmazonUploads {
            id: "reconcile".into(),
        },
    )?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    // Reconciliation proves byte availability only; it never completes the copy.
    assert!(shell.saved.as_ref().is_some_and(|s| {
        s.amazon_uploads[0].verified
            && core
                .receipt("copy")
                .is_ok_and(|r| r.phase == TransferPhase::Copying)
    }));
    Ok(())
}

#[test]
fn verified_amazon_fingerprint_survives_a_catalog_refresh() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(&core, copy_event()?)?;
    shell.run(
        &core,
        Event::ConfigureAmazon {
            credential_id: "credential".into(),
            now: 2.0,
        },
    )?;
    let snapshot = core
        .view()
        .state
        .snapshots
        .into_iter()
        .find(|s| s.provider == Provider::Amazon)
        .ok_or("snapshot")?;
    assert_eq!(snapshot.assets[0].resources[0].sha1.as_deref(), Some(SHA1));
    Ok(())
}

#[test]
fn corrupt_remote_original_never_completes_copy() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::CorruptOriginal,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert!(core.view().error.is_some());
    assert!(shell.saved.as_ref().is_some_and(|_| {
        core.receipt("copy")
            .is_ok_and(|r| r.phase != TransferPhase::Copied)
    }));
    Ok(())
}

#[test]
fn mismatched_readback_sha256_never_completes_an_amazon_copy() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::CorruptSha256,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 1);
    assert!(
        core.view()
            .error
            .is_some_and(|error| error.contains("SHA-256"))
    );
    assert!(shell.saved.as_ref().is_some_and(|state| {
        !state.amazon_uploads[0].verified
            && core
                .receipt("copy")
                .is_ok_and(|r| r.phase == TransferPhase::Copying)
    }));
    Ok(())
}

#[test]
fn connection_lists_amazon_assets_and_selects_a_preview() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::ConfigureAmazon {
            credential_id: "credential".into(),
            now: 1.0,
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert!(
        core.view()
            .photos
            .iter()
            .any(|p| p.assets.iter().any(|a| a.key.provider == Provider::Amazon))
    );
    assert!(
        core.view()
            .preview_sources
            .values()
            .any(|key| key.provider == Provider::Amazon)
    );
    Ok(())
}

#[test]
fn favorite_updates_are_read_back_from_amazon() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::ConfigureAmazon {
            credential_id: "credential".into(),
            now: 1.0,
        },
    )?;
    let key = AssetKey {
        provider: Provider::Amazon,
        scope: connection()?.scope,
        asset_id: "photo".into(),
    };
    shell.run(
        &core,
        Event::SetFavorite {
            keys: vec![key],
            value: true,
            expected_apple: vec![],
        },
    )?;
    assert_eq!(shell.patches, 1);
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert!(
        core.view()
            .photos
            .iter()
            .flat_map(|p| &p.assets)
            .any(|a| a.key.provider == Provider::Amazon && a.is_favorite)
    );
    Ok(())
}

#[test]
fn refresh_publishes_the_amazon_catalog_only_with_its_final_result() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        apple: vec![source("photo.jpg")?],
        ..Shell::default()
    };
    shell.run(&core, refresh_event())?;
    assert_eq!(shell.searches, 1);
    assert_eq!(shell.amazon_visible_during_search.first(), Some(&false));
    let snapshot = amazon_snapshot(&core).ok_or("missing admitted Amazon catalog")?;
    assert_eq!(snapshot.access, ScanAccess::Full);
    assert_eq!(snapshot.assets.len(), 1);
    Ok(())
}

#[test]
fn access_change_during_an_amazon_page_publishes_no_refresh_state() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        apple: vec![source("photo.jpg")?],
        interrupt_search: true,
        ..Shell::default()
    };
    shell.run(&core, refresh_event())?;
    assert_eq!(shell.searches, 1);
    assert!(core.view().error.is_some());
    // The stale page is neither saved nor published.
    assert!(
        shell
            .amazon_visible_during_search
            .iter()
            .all(|visible| !visible)
    );
    assert!(amazon_snapshot(&core).is_none_or(|s| s.assets.is_empty()));
    assert!(shell.saved.as_ref().is_none_or(|s| {
        s.snapshots
            .iter()
            .all(|s| s.provider != Provider::Amazon || s.assets.is_empty())
    }));
    Ok(())
}

#[test]
fn amazon_assets_are_not_queued_for_semantic_analysis() -> Result<(), String> {
    let mut state = state("photo.jpg")?;
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Amazon,
        scope: connection()?.scope,
        assets: vec![
            serde_json::from_value::<Node>(node(false))
                .map_err(|e| e.to_string())?
                .record(&connection()?),
        ],
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
    });
    let providers: Vec<_> = suwop_core::analysis::visible_assets(&state)
        .map(|a| a.key.provider)
        .collect();
    assert_eq!(providers, [Provider::Apple]);
    Ok(())
}

#[test]
fn returned_upload_id_is_journaled_before_a_failed_readback() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::NodeRead,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_some());
    let saved = shell.saved.as_ref().ok_or("missing saved state")?;
    assert_eq!(saved.amazon_uploads[0].node_id.as_deref(), Some("photo"));
    assert!(!saved.amazon_uploads[0].verified);
    // A library beyond the listing cap: only the journaled ID can resolve it.
    shell.fault = Fault::HugeLibrary;
    shell.run(&core, resolve_event())?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!((shell.posts, shell.searches, shell.downloads), (1, 0, 1));
    let saved = shell.saved.as_ref().ok_or("missing saved state")?;
    assert!(saved.amazon_uploads[0].verified);
    assert_eq!(core.receipt("copy")?.phase, TransferPhase::Copying);
    Ok(())
}

#[test]
fn invalid_returned_upload_id_keeps_the_ambiguous_fence() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell {
        fault: Fault::InvalidId,
        ..Shell::default()
    };
    shell.run(&core, copy_event()?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_some());
    let saved = shell.saved.as_ref().ok_or("missing saved state")?;
    assert!(saved.amazon_uploads[0].node_id.is_none() && !saved.amazon_uploads[0].verified);
    shell.fault = Fault::None;
    shell.run(&core, copy_event_id("next")?)?;
    assert_eq!((shell.attempts, shell.posts), (1, 1));
    assert!(core.view().error.is_some_and(|e| e.contains("未確定")));
    Ok(())
}

#[test]
fn reconciliation_reads_only_the_destination_when_the_source_is_gone() -> Result<(), String> {
    let mut hidden = source("photo.jpg")?;
    hidden.apple_visibility = AppleVisibility::Hidden;
    for apple in [None, Some(hidden)] {
        let core = fenced_core(apple, false)?;
        let mut shell = Shell::default();
        shell.run(&core, resolve_event())?;
        assert!(core.view().error.is_none(), "{:?}", core.view().error);
        // GET-only destination reads: no write, no source export.
        assert_eq!(
            (shell.attempts, shell.patches, shell.apple_exports),
            (0, 0, 0)
        );
        assert!(shell.methods.iter().all(|m| m == "GET"));
        assert_eq!((shell.searches, shell.downloads), (1, 1));
        let saved = shell.saved.as_ref().ok_or("missing saved state")?;
        assert_eq!(saved.amazon_uploads[0].node_id.as_deref(), Some("photo"));
        assert!(saved.amazon_uploads[0].verified);
        // Never completes the copy or creates Move/deletion authority.
        assert_eq!(core.receipt("copy")?.phase, TransferPhase::Copying);
        assert_eq!(
            core.receipt("copy")?.destination,
            [] as [suwop_core::domain::StoredAsset; 0]
        );
    }
    Ok(())
}

#[test]
fn reconciliation_never_reads_a_protected_destination() -> Result<(), String> {
    let core = fenced_core(Some(source("photo.jpg")?), true)?;
    let mut shell = Shell::default();
    shell.run(&core, resolve_event())?;
    assert!(core.view().error.is_some());
    assert_eq!((shell.searches, shell.downloads), (1, 0));
    assert!(
        shell
            .saved
            .as_ref()
            .is_some_and(|s| !s.amazon_uploads[0].verified)
    );
    Ok(())
}

#[test]
fn adopted_connection_without_an_inventory_is_unavailable_not_absent() -> Result<(), String> {
    let core = core_from(with_indexed_immich(state("photo.jpg")?));
    let mut shell = Shell {
        fault: Fault::Search,
        ..Shell::default()
    };
    shell.run(&core, configure_event("fresh"))?;
    assert!(core.view().error.is_some());
    let scope = connection()?.scope;
    let saved = shell.saved.as_ref().ok_or("missing saved state")?;
    assert!(
        saved
            .snapshots
            .iter()
            .any(|s| s.provider == Provider::Amazon
                && s.scope == scope
                && s.access == ScanAccess::Unavailable)
    );
    for snapshots in [saved.snapshots.clone(), core.view().state.snapshots] {
        assert!(
            suwop_core::domain::catalog(&snapshots, &[])
                .iter()
                .all(|p| p.presence != Presence::AppleOnly)
        );
    }
    Ok(())
}

#[test]
fn upload_record_phases_are_explicit() -> Result<(), String> {
    let mut record = UploadRecord {
        receipt_id: "copy".into(),
        scope: connection()?.scope,
        name: "photo.jpg".into(),
        signature: FileSignature {
            sha256: SHA256.into(),
            bytes: 3,
        },
        md5: MD5.into(),
        node_id: None,
        verified: false,
    };
    assert_eq!(record.phase(), UploadRecordPhase::Submitting);
    record.node_id = Some("photo".into());
    assert_eq!(record.phase(), UploadRecordPhase::Created);
    record.verified = true;
    assert_eq!(record.phase(), UploadRecordPhase::Verified);
    Ok(())
}

#[test]
fn a_saved_receipt_id_is_never_reused_and_uploads_name_their_own_receipt() -> Result<(), String> {
    let mut library = state("photo.jpg")?;
    let earlier = TransferReceipt {
        id: "copy".into(),
        created_at: 0.5,
        phase: TransferPhase::Copying,
        intent: TransferIntent::Copy,
        source: vec![source("photo.jpg")?],
        destination: vec![],
        destination_provider: Provider::Amazon,
        destination_scope: connection()?.scope,
        signatures: [FileSignature {
            sha256: SHA256.into(),
            bytes: 3,
        }]
        .into(),
    };
    library.receipts = vec![earlier];
    let core = core_from(library);
    let mut shell = Shell::default();
    // Reusing a saved receipt ID would overwrite its record: refused before IO.
    shell.run(&core, copy_event()?)?;
    assert!(core.view().error.is_some());
    assert_eq!((shell.attempts, shell.apple_exports), (0, 0));
    assert!(shell.saved.is_none());
    shell.run(&core, copy_event_id("next")?)?;
    assert_eq!(shell.posts, 1);
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let saved = shell.saved.as_ref().ok_or("missing saved state")?;
    assert_eq!(saved.amazon_uploads.len(), 1);
    assert_eq!(saved.amazon_uploads[0].receipt_id, "next");
    let phase = |id: &str| core.receipt(id).ok().map(|r| r.phase);
    assert_eq!(phase("copy"), Some(TransferPhase::Copying));
    assert_eq!(phase("next"), Some(TransferPhase::Copied));
    Ok(())
}

#[test]
fn identical_originals_in_one_amazon_copy_stop_before_any_post() -> Result<(), String> {
    let mut state = state("photo.jpg")?;
    state.snapshots[0].assets.push(twin()?);
    let core = core_from(state);
    let mut shell = Shell {
        twins: true,
        ..Shell::default()
    };
    shell.run(
        &core,
        Event::CopyTo {
            keys: vec![source("photo.jpg")?.key, twin()?.key],
            destination: Provider::Amazon,
            intent: TransferIntent::Copy,
            id: "copy".into(),
            now: 1.0,
        },
    )?;
    assert_eq!((shell.attempts, shell.posts), (0, 0));
    assert!(core.view().error.is_some());
    assert_eq!(
        core.view().state.amazon_uploads,
        [] as [suwop_core::amazon::UploadRecord; 0]
    );
    assert_eq!(core.receipt("copy")?.phase, TransferPhase::Copying);
    Ok(())
}

#[test]
fn a_move_with_amazon_on_either_side_is_refused_before_any_io() -> Result<(), String> {
    let core = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::CopyTo {
            keys: vec![source("photo.jpg")?.key],
            destination: Provider::Amazon,
            intent: TransferIntent::Move,
            id: "move".into(),
            now: 1.0,
        },
    )?;
    assert!(core.view().error.is_some_and(|e| e.contains("移動")));
    assert_eq!((shell.attempts, shell.apple_exports), (0, 0));
    assert!(shell.saved.is_none());
    Ok(())
}

#[test]
fn connected_library_whose_root_read_fails_never_claims_apple_only() -> Result<(), String> {
    // A connected state persisted before any Amazon inventory existed.
    let core = core_from(with_indexed_immich(state("photo.jpg")?));
    let mut shell = Shell {
        apple: vec![source("photo.jpg")?],
        fault: Fault::Connect,
        ..Shell::default()
    };
    shell.run(&core, refresh_event())?;
    let snapshot = amazon_snapshot(&core).ok_or("missing Amazon placeholder")?;
    assert_eq!(snapshot.access, ScanAccess::Unavailable);
    assert!(
        suwop_core::domain::catalog(&core.view().state.snapshots, &[])
            .iter()
            .all(|p| p.presence != Presence::AppleOnly)
    );
    Ok(())
}

/// Live journal corpus shared with the Swift wire tests; `validStates[0]` holds
/// an uncertain Live batch over Immich originals in `wire-owner-scope`.
fn live_library() -> Result<CatalogFixture, String> {
    let corpus: Value = serde_json::from_str(include_str!("../fixtures/live-journal-wire.json"))
        .map_err(|e| e.to_string())?;
    serde_json::from_value(corpus["validStates"][0]["library"].clone()).map_err(|e| e.to_string())
}
fn live_held_key() -> Result<AssetKey, String> {
    let library = live_library()?;
    let batch = library.immich_live_operations.first().ok_or("batch")?;
    Ok(batch
        .intent
        .resources
        .first()
        .ok_or("resource")?
        .initial
        .key
        .clone())
}
/// The upstream Amazon catalog (schema 9) never contains Live journal fields.
fn amazon_v9_catalog() -> Result<Value, String> {
    amazon_v9_from(&state("photo.jpg")?)
}
fn amazon_v9_from(library: &CatalogFixture) -> Result<Value, String> {
    let mut raw = serde_json::to_value(library).map_err(|e| e.to_string())?;
    raw["schemaVersion"] = json!(9);
    let object = raw.as_object_mut().ok_or("object")?;
    for field in [
        "metadataOperations",
        "externalImports",
        "immichLiveOperations",
        "immichLiveUnstartedClosures",
    ] {
        object.remove(field).ok_or("live field")?;
    }
    Ok(raw)
}

#[test]
fn amazon_schema_nine_catalog_migrates_to_live_schema_ten_keeping_amazon_fields()
-> Result<(), String> {
    // A real verified Amazon copy journal, as an upstream build would have saved it.
    let core = core("photo.jpg")?;
    let mut shell = Shell::default();
    shell.run(&core, copy_event()?)?;
    let copied = shell.saved.ok_or("missing saved state")?;
    assert_ne!(
        copied.amazon_uploads,
        [] as [suwop_core::amazon::UploadRecord; 0]
    );
    let raw = amazon_v9_from(&copied)?;
    let expected_connection = raw["amazonConnection"].clone();
    let expected_uploads = raw["amazonUploads"].clone();
    let migrated = suwop_core::app::CatalogFixture::try_from(raw)?;
    assert_eq!(
        migrated.schema_version,
        suwop_core::immich_live_writes::CURRENT_SCHEMA_VERSION
    );
    assert_eq!(migrated.schema_version, 12);
    assert_eq!(
        serde_json::to_value(&migrated.amazon_connection).map_err(|e| e.to_string())?,
        expected_connection
    );
    assert_eq!(
        serde_json::to_value(&migrated.amazon_connections).map_err(|e| e.to_string())?,
        json!([expected_connection])
    );
    assert_eq!(
        serde_json::to_value(&migrated.amazon_uploads).map_err(|e| e.to_string())?,
        expected_uploads
    );
    assert_eq!(
        migrated.immich_live_operations,
        [] as [suwop_core::immich_live_writes::Batch; 0]
    );
    assert_eq!(
        migrated.immich_live_unstarted_closures,
        [] as [suwop_core::immich_live_writes::UnstartedClosure; 0]
    );
    Ok(())
}

#[test]
fn schema_nine_with_live_fields_and_malformed_schema_ten_are_rejected() -> Result<(), String> {
    let live = serde_json::to_value(live_library()?).map_err(|e| e.to_string())?;
    for field in [
        "metadataOperations",
        "externalImports",
        "immichLiveOperations",
        "immichLiveUnstartedClosures",
    ] {
        // Schema 9 is the Amazon catalog: any Live record there is not ours to interpret.
        let mut raw = amazon_v9_catalog()?;
        raw[field] = if field == "immichLiveOperations" {
            live[field].clone()
        } else {
            json!([])
        };
        assert!(
            suwop_core::app::CatalogFixture::try_from(raw).is_err(),
            "{field}"
        );
        let mut current = serde_json::to_value(state("photo.jpg")?).map_err(|e| e.to_string())?;
        suwop_core::app::CatalogFixture::try_from(current.clone())?;
        current[field] = json!({});
        assert!(
            suwop_core::app::CatalogFixture::try_from(current).is_err(),
            "{field}"
        );
    }
    Ok(())
}

#[test]
fn configuring_amazon_persists_the_active_account_and_keeps_the_live_journal() -> Result<(), String>
{
    let mut library = state("photo.jpg")?;
    library.amazon_connection = None;
    library.immich_live_operations = live_library()?.immich_live_operations;
    let core = core_from(library.clone());
    let mut shell = Shell::default();
    shell.run(&core, configure_event("credential"))?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let saved = shell.saved.ok_or("missing saved state")?;
    assert!(saved.amazon_connection.is_some());
    assert_eq!(
        core.catalog
            .read(|tx| tx.journal_page::<suwop_core::immich_live_writes::Batch>(None, 100))
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|(_, r)| r.value)
            .collect::<Vec<_>>(),
        library.immich_live_operations
    );
    Ok(())
}

#[test]
fn live_held_immich_original_cannot_be_copied_to_amazon() -> Result<(), String> {
    let held = live_held_key()?;
    let held_core = |journal: bool| -> Result<TestCore, String> {
        let mut library = state("photo.jpg")?;
        let mut asset = source("held.jpg")?;
        asset.key = held.clone();
        library.snapshots.push(LibrarySnapshot {
            provider: Provider::Immich,
            scope: held.scope.clone(),
            assets: vec![asset],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        });
        if journal {
            library.immich_live_operations = live_library()?.immich_live_operations;
        }
        Ok(TestCore::new_with(
            TestApp,
            TestLibrary {
                state: library,
                model: suwop_core::app::Model {
                    session: Some(suwop_core::immich::Session {
                        ordinary_content_guard: None,
                        ordinary_content_context: None,
                        endpoint: "https://test/api".into(),
                        key: "test".into(),
                        user_id: "owner".into(),
                        scope: held.scope.clone(),
                        version: suwop_core::immich::Version {
                            major: 3,
                            minor: 3,
                            patch: 3,
                        },
                    }),
                    ready: true,
                    ..suwop_core::app::Model::default()
                },
            },
        ))
    };
    let copy = || Event::CopyTo {
        keys: vec![held.clone()],
        destination: Provider::Amazon,
        intent: TransferIntent::Copy,
        id: "copy".into(),
        now: 1.0,
    };
    let refusal = "Apple Photos の可視性を確認して一覧を更新してください。";
    let core = held_core(true)?;
    let mut shell = Shell::default();
    shell.run(&core, copy())?;
    assert_eq!(core.view().error.as_deref(), Some(refusal));
    assert_eq!((shell.attempts, shell.posts), (0, 0));
    assert_eq!(shell.methods, [] as [String; 0]);
    assert!(shell.saved.is_none());
    // Control: without the Live journal the same key passes the content check.
    let control = held_core(false)?;
    let mut shell = Shell::default();
    shell.run(&control, copy())?;
    assert_ne!(control.view().error.as_deref(), Some(refusal));
    Ok(())
}

fn second_connection() -> Result<Connection, String> {
    let mut connection = connection()?;
    connection.credential_id = "second-credential".into();
    connection.owner_id = "second-owner".into();
    connection.scope = "amazon.co.jp|second-owner".into();
    Ok(connection)
}

fn roster_state() -> Result<CatalogFixture, String> {
    let mut state = state("photo.jpg")?;
    state.amazon_connections = vec![connection()?, second_connection()?];
    for connection in &state.amazon_connections {
        state.snapshots.push(LibrarySnapshot {
            provider: Provider::Amazon,
            scope: connection.scope.clone(),
            assets: vec![],
            access: ScanAccess::Full,
            scanned_at: Some(1.0),
        });
    }
    Ok(state)
}

fn roster_shell() -> Shell {
    Shell {
        owners: [("second-credential".into(), "second-owner".into())].into(),
        ..Shell::default()
    }
}

#[test]
fn adding_amazon_account_preserves_active_account_and_its_catalog() -> Result<(), String> {
    let mut state = state("photo.jpg")?;
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Amazon,
        scope: connection()?.scope,
        assets: vec![],
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
    });
    let core = core_from(state);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::AddAmazonConnection {
            credential_id: "second-credential".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    let saved = shell.saved.ok_or("missing saved roster")?;
    assert_eq!(
        saved.amazon_connection.ok_or("missing active")?.scope,
        connection()?.scope
    );
    assert_eq!(saved.amazon_connections.len(), 2);
    assert_eq!(
        saved
            .snapshots
            .iter()
            .filter(|s| s.provider == Provider::Amazon)
            .count(),
        2
    );
    assert!(
        saved
            .snapshots
            .iter()
            .any(|s| s.scope == "amazon.co.jp|second-owner" && s.access == ScanAccess::Full)
    );
    assert_eq!(shell.removed, [] as [String; 0]);
    Ok(())
}

#[test]
fn adding_the_first_amazon_account_makes_it_active() -> Result<(), String> {
    let mut state = state("photo.jpg")?;
    state.amazon_connection = None;
    state.amazon_connections.clear();
    let core = core_from(state);
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::AddAmazonConnection {
            credential_id: "credential".into(),
            now: 2.0,
        },
    )?;
    let saved = shell.saved.ok_or("missing saved roster")?;
    assert_eq!(
        saved.amazon_connection.ok_or("missing active")?.scope,
        connection()?.scope
    );
    assert_eq!(saved.amazon_connections.len(), 1);
    Ok(())
}

#[test]
fn amazon_roster_refresh_isolates_failed_account() -> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.failed_accounts.insert("credential".into());
    shell.run(&core, refresh_event())?;
    let saved = core.view().state;
    assert!(
        saved
            .snapshots
            .iter()
            .any(|s| s.scope == "amazon.co.jp|owner" && s.access == ScanAccess::Unavailable)
    );
    assert!(
        saved
            .snapshots
            .iter()
            .any(|s| s.scope == "amazon.co.jp|second-owner"
                && s.access == ScanAccess::Full
                && s.assets.len() == 1)
    );
    assert!(
        shell
            .requested_accounts
            .iter()
            .any(|id| id == "second-credential")
    );
    Ok(())
}

#[test]
fn reconnecting_amazon_account_rejects_wrong_owner_and_keeps_other_credentials()
-> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell
        .owners
        .insert("fresh-wrong".into(), "second-owner".into());
    shell.run(
        &core,
        Event::ReconnectAmazonConnection {
            scope: connection()?.scope,
            credential_id: "fresh-wrong".into(),
            now: 2.0,
        },
    )?;
    assert!(
        core.view()
            .error
            .is_some_and(|e| e.contains("アカウントが違います"))
    );
    assert_eq!(core.view().state.amazon_connections.len(), 2);
    assert_eq!(shell.removed, ["fresh-wrong"]);
    assert!(shell.saved.is_none());
    Ok(())
}

#[test]
fn reconnecting_an_unregistered_amazon_scope_is_rejected_and_cleans_the_login() -> Result<(), String>
{
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::ReconnectAmazonConnection {
            scope: "amazon.co.jp|nobody".into(),
            credential_id: "fresh".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.removed, ["fresh"]);
    assert_eq!(shell.requested_accounts, [] as [String; 0]);
    assert!(shell.saved.is_none());
    Ok(())
}

#[test]
fn reconnecting_the_active_amazon_account_replaces_its_credential_in_roster_and_alias()
-> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::ReconnectAmazonConnection {
            scope: connection()?.scope,
            credential_id: "fresh".into(),
            now: 2.0,
        },
    )?;
    let saved = shell.saved.ok_or("missing saved roster")?;
    assert_eq!(
        saved
            .amazon_connection
            .as_ref()
            .map(|c| c.credential_id.as_str()),
        Some("fresh")
    );
    assert_eq!(saved.amazon_connections.len(), 2);
    let scope = connection()?.scope;
    assert!(
        saved
            .amazon_connections
            .iter()
            .any(|c| c.scope == scope && c.credential_id == "fresh")
    );
    assert_eq!(shell.removed, ["credential"]);
    Ok(())
}

#[test]
fn disconnecting_secondary_amazon_preserves_primary_and_transfer_fences() -> Result<(), String> {
    let mut state = roster_state()?;
    state.amazon_uploads.push(UploadRecord {
        receipt_id: "uncertain".into(),
        scope: second_connection()?.scope,
        name: "photo.jpg".into(),
        signature: FileSignature {
            sha256: SHA256.into(),
            bytes: 3,
        },
        md5: MD5.into(),
        node_id: None,
        verified: false,
    });
    let original_journal = state.amazon_uploads.clone();
    let core = core_from(state);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::DisconnectAmazonConnection {
            scope: second_connection()?.scope,
        },
    )?;
    let saved = shell.saved.ok_or("missing saved roster")?;
    assert_eq!(saved.amazon_connections.len(), 1);
    assert_eq!(
        saved.amazon_connection.ok_or("missing active")?.scope,
        connection()?.scope
    );
    assert_eq!(
        core.catalog
            .read(|tx| tx.journal_page::<UploadRecord>(None, 100))
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|(_, r)| r.value)
            .collect::<Vec<_>>(),
        original_journal
    );
    assert!(
        saved
            .snapshots
            .iter()
            .any(|s| s.scope == "amazon.co.jp|owner")
    );
    assert!(
        !saved
            .snapshots
            .iter()
            .any(|s| s.scope == "amazon.co.jp|second-owner")
    );
    assert_eq!(shell.removed, ["second-credential"]);
    Ok(())
}

#[test]
fn disconnecting_the_active_amazon_account_leaves_no_active_account_and_provider_copy_refuses()
-> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::DisconnectAmazonConnection {
            scope: connection()?.scope,
        },
    )?;
    let saved = shell.saved.clone().ok_or("missing saved roster")?;
    assert!(saved.amazon_connection.is_none());
    assert_eq!(saved.amazon_connections.len(), 1);
    assert_eq!(
        saved.amazon_connections[0].scope,
        second_connection()?.scope
    );
    assert_eq!(shell.removed, ["credential"]);
    assert!(core.view().can_transfer);

    shell.saved = None;
    shell.run(
        &core,
        Event::CopyTo {
            keys: vec![source("photo.jpg")?.key],
            destination: Provider::Amazon,
            intent: TransferIntent::Copy,
            id: "no-active".into(),
            now: 3.0,
        },
    )?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.requested_accounts, [] as [String; 0]);
    assert_eq!((shell.attempts, shell.apple_exports), (0, 0));
    assert!(shell.saved.is_none());
    Ok(())
}

#[test]
fn disconnecting_the_last_amazon_account_clears_the_active_alias() -> Result<(), String> {
    let core = core_from(state("photo.jpg")?);
    let mut shell = Shell::default();
    shell.run(&core, Event::DisconnectAmazon)?;
    let saved = shell.saved.ok_or("missing saved roster")?;
    assert!(saved.amazon_connection.is_none());
    assert!(saved.amazon_connections.is_empty());
    Ok(())
}

#[test]
fn disconnecting_an_unregistered_amazon_scope_is_rejected() -> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::DisconnectAmazonConnection {
            scope: "amazon.co.jp|nobody".into(),
        },
    )?;
    assert!(core.view().error.is_some());
    assert!(shell.saved.is_none());
    assert_eq!(shell.removed, [] as [String; 0]);
    Ok(())
}

#[test]
fn activating_amazon_account_is_durable_and_never_deletes_credentials() -> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::ActivateAmazonConnection {
            scope: second_connection()?.scope,
        },
    )?;
    let saved = shell.saved.ok_or("missing saved roster")?;
    assert_eq!(
        saved.amazon_connection.ok_or("missing active")?.scope,
        second_connection()?.scope
    );
    assert_eq!(saved.amazon_connections.len(), 2);
    assert_eq!(shell.removed, [] as [String; 0]);
    assert_eq!(shell.requested_accounts, [] as [String; 0]);
    Ok(())
}

#[test]
fn failed_amazon_roster_save_keeps_all_existing_accounts_and_preserves_new_login()
-> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.fault = Fault::Persist;
    shell
        .owners
        .insert("third-credential".into(), "third-owner".into());
    shell.run(
        &core,
        Event::AddAmazonConnection {
            credential_id: "third-credential".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_some());
    assert_eq!(core.view().state.amazon_connections.len(), 2);
    assert_eq!(shell.removed, [] as [String; 0]);
    Ok(())
}

#[test]
fn lost_amazon_roster_save_reply_preserves_the_durable_new_credential() -> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.fault = Fault::PersistReplyLost;
    shell
        .owners
        .insert("third-credential".into(), "third-owner".into());
    shell.run(
        &core,
        Event::AddAmazonConnection {
            credential_id: "third-credential".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_some());
    assert_eq!(core.view().state.amazon_connections.len(), 2);
    let durable = shell.saved.ok_or("missing durable save")?;
    assert_eq!(durable.amazon_connections.len(), 3);
    assert!(
        durable
            .amazon_connections
            .iter()
            .any(|c| c.credential_id == "third-credential")
    );
    assert_eq!(shell.removed, [] as [String; 0]);
    Ok(())
}

#[test]
fn reused_amazon_credential_cannot_change_its_authenticated_owner() -> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell
        .owners
        .insert("credential".into(), "different-owner".into());
    shell.run(
        &core,
        Event::AddAmazonConnection {
            credential_id: "credential".into(),
            now: 2.0,
        },
    )?;
    assert!(
        core.view()
            .error
            .is_some_and(|e| e.contains("所有者が変わりました"))
    );
    assert_eq!(shell.removed, [] as [String; 0]);
    assert!(shell.saved.is_none());
    assert_eq!(core.view().state.amazon_connections.len(), 2);
    Ok(())
}

#[test]
fn duplicate_amazon_scope_is_rejected_before_activation_or_network() -> Result<(), String> {
    let mut state = roster_state()?;
    state.amazon_connections.push(second_connection()?);
    let core = core_from(roster_state()?);
    assert!(core.catalog.write(|tx| tx.put_connections(&state)).is_err());
    let saved = core
        .catalog
        .read(|tx| {
            let rows = tx.connections::<CatalogFixture>()?;
            Ok((rows.amazon_connection, rows.amazon_connections))
        })
        .map_err(|e| e.to_string())?;
    assert_eq!(saved.1.len(), 2);
    assert_eq!(saved.0.ok_or("active")?.scope, connection()?.scope);
    Ok(())
}

#[test]
fn amazon_created_destination_is_privacy_checked_before_any_readback() -> Result<(), String> {
    let mut state = state("photo.jpg")?;
    state.protected_entries.push(PersistentProtectedEntry {
        id: "protected".into(),
        key: amazon_key()?,
    });
    let core = core_from(state);
    let mut shell = Shell::default();
    shell.run(&core, copy_event()?)?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.posts, 1);
    assert_eq!((shell.node_reads, shell.downloads), (0, 0));
    let saved = shell.saved.ok_or("missing saved upload journal")?;
    assert_eq!(saved.amazon_uploads[0].node_id.as_deref(), Some("photo"));
    assert!(!saved.amazon_uploads[0].verified);
    assert_eq!(core.receipt("copy")?.phase, TransferPhase::Copying);
    Ok(())
}

fn connection_target(scope: &str) -> suwop_core::browser::GalleryDestinationKey {
    suwop_core::browser::GalleryDestinationKey {
        provider: Provider::Amazon,
        scope: scope.into(),
    }
}

#[test]
fn scoped_copy_to_secondary_amazon_keeps_primary_and_binds_receipt_and_readback()
-> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::CopyToConnection {
            intent: TransferIntent::Copy,
            keys: vec![source("photo.jpg")?.key],
            destination: connection_target(&second_connection()?.scope),
            id: "secondary-copy".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!(shell.posts, 1);
    let saved = shell.saved.ok_or("missing saved copy")?;
    assert_eq!(
        saved.amazon_connection.ok_or("missing active")?.scope,
        connection()?.scope
    );
    assert_eq!(
        core.receipt("secondary-copy")?.destination_scope,
        second_connection()?.scope
    );
    assert_eq!(core.receipt("secondary-copy")?.phase, TransferPhase::Copied);
    assert!(saved.amazon_uploads[0].verified);
    assert_eq!(saved.amazon_uploads[0].scope, second_connection()?.scope);
    assert!(
        shell
            .requested_accounts
            .iter()
            .all(|id| id == "second-credential")
    );
    Ok(())
}

#[test]
fn scoped_amazon_to_amazon_copy_routes_distinct_source_and_destination_accounts()
-> Result<(), String> {
    let mut state = roster_state()?;
    let original = serde_json::from_value::<Node>(node(false))
        .map_err(|e| e.to_string())?
        .record(&connection()?);
    let source_key = original.key.clone();
    state
        .snapshots
        .iter_mut()
        .find(|s| s.provider == Provider::Amazon && s.scope == source_key.scope)
        .ok_or("missing source snapshot")?
        .assets
        .push(original);
    let core = core_from(state);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::CopyToConnection {
            intent: TransferIntent::Copy,
            keys: vec![source_key],
            destination: connection_target(&second_connection()?.scope),
            id: "same-provider-copy".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_eq!(shell.uploaded_accounts, ["second-credential"]);
    assert!(shell.requested_accounts.iter().any(|id| id == "credential"));
    assert!(
        shell
            .requested_accounts
            .iter()
            .any(|id| id == "second-credential")
    );
    assert!(shell.saved.is_some());
    assert_eq!(
        core.receipt("same-provider-copy")?.source[0].key.scope,
        connection()?.scope
    );
    assert_eq!(
        core.receipt("same-provider-copy")?.destination[0].key.scope,
        second_connection()?.scope
    );
    assert_eq!(
        core.receipt("same-provider-copy")?.phase,
        TransferPhase::Copied
    );
    Ok(())
}

#[test]
fn scoped_copy_rejections_stop_before_any_network_or_receipt() -> Result<(), String> {
    let apple = source("photo.jpg")?.key;
    let amazon_source = amazon_key()?;
    let cases = [
        (
            "unregistered destination",
            vec![apple.clone()],
            connection_target("amazon.co.jp|nobody"),
            TransferIntent::Copy,
        ),
        (
            "same account as the source",
            vec![amazon_source.clone()],
            connection_target(&amazon_source.scope),
            TransferIntent::Copy,
        ),
        (
            "source outside the catalog",
            vec![AssetKey {
                asset_id: "missing".into(),
                ..apple.clone()
            }],
            connection_target(&second_connection()?.scope),
            TransferIntent::Copy,
        ),
        (
            "move to a non-active account",
            vec![apple.clone()],
            connection_target(&second_connection()?.scope),
            TransferIntent::Move,
        ),
    ];
    for (name, keys, destination, intent) in cases {
        let mut state = roster_state()?;
        state
            .snapshots
            .iter_mut()
            .find(|s| s.provider == Provider::Amazon && s.scope == amazon_source.scope)
            .ok_or("snapshot")?
            .assets
            .push(
                serde_json::from_value::<Node>(node(false))
                    .map_err(|e| e.to_string())?
                    .record(&connection()?),
            );
        let core = core_from(state);
        let mut shell = roster_shell();
        shell.run(
            &core,
            Event::CopyToConnection {
                keys,
                destination,
                intent,
                id: "rejected".into(),
                now: 2.0,
            },
        )?;
        assert!(core.view().error.is_some(), "{name}");
        assert_eq!((shell.attempts, shell.posts), (0, 0), "{name}");
        assert!(shell.saved.is_none(), "{name}");
    }
    Ok(())
}

#[test]
fn legacy_provider_only_copy_never_silently_selects_a_secondary_amazon_account()
-> Result<(), String> {
    let core = core_from(roster_state()?);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::CopyTo {
            keys: vec![AssetKey {
                provider: Provider::Amazon,
                scope: second_connection()?.scope,
                asset_id: "photo".into(),
            }],
            destination: Provider::Apple,
            intent: TransferIntent::Copy,
            id: "legacy-secondary".into(),
            now: 2.0,
        },
    )?;
    assert!(core.view().error.is_some());
    assert_eq!(shell.requested_accounts, [] as [String; 0]);
    assert_eq!((shell.attempts, shell.apple_exports), (0, 0));
    assert!(shell.saved.is_none());
    Ok(())
}

#[test]
fn amazon_favorites_route_to_the_keys_account_and_reject_another_scope() -> Result<(), String> {
    let mut state = roster_state()?;
    let second = serde_json::from_value::<Node>({
        let mut value = node(false);
        value["ownerId"] = json!("second-owner");
        value
    })
    .map_err(|e| e.to_string())?
    .record(&second_connection()?);
    let key = second.key.clone();
    state
        .snapshots
        .iter_mut()
        .find(|s| s.provider == Provider::Amazon && s.scope == key.scope)
        .ok_or("second snapshot")?
        .assets
        .push(second);
    let core = core_from(state);
    let mut shell = roster_shell();
    shell.run(
        &core,
        Event::SetFavorite {
            keys: vec![key],
            value: true,
            expected_apple: vec![],
        },
    )?;
    assert!(core.view().error.is_none(), "{:?}", core.view().error);
    assert_ne!(shell.requested_accounts, [] as [String; 0]);
    assert!(
        shell
            .requested_accounts
            .iter()
            .all(|id| id == "second-credential")
    );
    Ok(())
}

#[cfg(feature = "test-support")]
#[test]
fn catalog_refresh_includes_amazon_photos() -> Result<(), Box<dyn std::error::Error>> {
    let mut library = crate::library::TestLibrary::new()?;
    let initial = state("photo.jpg")?;
    library.catalog.write(|tx| tx.put_connections(&initial))?;
    let mut shell = Shell::default();
    library.refresh(|op| shell.handle(op))?;
    let page = library.gallery()?;
    assert_eq!(page.tiles.len(), 1);
    assert_eq!(page.tiles[0].preview.key, amazon_key()?);
    assert_eq!(page.tiles[0].presence, Presence::Amazon);
    Ok(())
}

#[test]
fn incomplete_or_repeated_amazon_pages_keep_only_committed_records_unavailable()
-> Result<(), String> {
    for bad in [
        json!({"count":2,"data":[]}),
        json!({"count":3,"data":[node(false)]}),
        json!({"count":2,"data":[node(false)]}),
    ] {
        let core = core("photo.jpg")?;
        let mut shell = Shell {
            apple: vec![source("photo.jpg")?],
            pages: [json!({"count":2,"data":[node(true)]}), bad].into(),
            ..Shell::default()
        };
        shell.run(&core, refresh_event())?;
        assert_eq!(shell.searches, 2);
        assert!(core.view().error.is_some());
        assert!(core.asset(&amazon_key()?)?.is_favorite);
        assert!(amazon_snapshot(&core).is_none_or(|s| s.access == ScanAccess::Unavailable));
        shell.run(&core, refresh_event())?;
        assert_eq!(
            amazon_snapshot(&core).ok_or("no snapshot")?.access,
            ScanAccess::Full
        );
        assert!(!core.asset(&amazon_key()?)?.is_favorite);
    }
    Ok(())
}

#[test]
fn automatic_apple_copy_is_scoped_verified_and_does_not_repeat() -> Result<(), String> {
    let mut fixture = state("photo.jpg")?;
    let target = suwop_core::browser::GalleryDestinationKey {
        provider: Provider::Amazon,
        scope: connection()?.scope,
    };
    fixture.snapshots.push(LibrarySnapshot {
        provider: Provider::Amazon,
        scope: target.scope.clone(),
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
        assets: vec![],
    });
    let core = core_from(fixture);
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::SetAutoCopy {
            destination: target.clone(),
            mode: suwop_core::query::CopyMode::IncludeExisting,
        },
    )?;
    assert_eq!(core.view().error, None);
    let event = Event::CopyNext {
        keys: vec![source("photo.jpg")?.key],
        destination: target,
        repair: None,
        id: "copy".into(),
        now: 1.0,
    };
    shell.run(&core, event.clone())?;
    assert_eq!(core.view().error, None);
    assert_eq!(shell.posts, 1);
    assert_eq!(core.receipt("copy")?.phase, TransferPhase::Copied);
    shell.run(&core, event)?;
    assert_eq!(shell.posts, 1);
    Ok(())
}

#[test]
fn automatic_copy_checks_unindexed_amazon_inventory_before_post() -> Result<(), String> {
    let mut fixture = state("photo.jpg")?;
    let target = suwop_core::browser::GalleryDestinationKey {
        provider: Provider::Amazon,
        scope: connection()?.scope,
    };
    let remote = serde_json::from_value::<Node>(node(false))
        .map_err(|e| e.to_string())?
        .record(&connection()?);
    assert!(remote.resources[0].sha1.is_none());
    fixture.snapshots.push(LibrarySnapshot {
        provider: Provider::Amazon,
        scope: target.scope.clone(),
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
        assets: vec![remote],
    });
    let core = core_from(fixture);
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::SetAutoCopy {
            destination: target.clone(),
            mode: suwop_core::query::CopyMode::IncludeExisting,
        },
    )?;
    shell.run(
        &core,
        Event::CopyNext {
            keys: vec![source("photo.jpg")?.key],
            destination: target,
            repair: None,
            id: "copy".into(),
            now: 1.0,
        },
    )?;
    assert_eq!(core.view().error, None);
    assert_eq!(shell.posts, 0);
    Ok(())
}

#[test]
fn new_only_sends_later_insertions_even_if_capture_date_is_old() -> Result<(), String> {
    let mut fixture = state("photo.jpg")?;
    let mut original = fixture.snapshots[0].assets.remove(0);
    original.captured_at = Some(10.0);
    let target = suwop_core::browser::GalleryDestinationKey {
        provider: Provider::Amazon,
        scope: connection()?.scope,
    };
    fixture.snapshots.push(LibrarySnapshot {
        provider: Provider::Amazon,
        scope: target.scope.clone(),
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
        assets: vec![],
    });
    let core = core_from(fixture);
    let mut shell = Shell::default();
    shell.run(
        &core,
        Event::SetAutoCopy {
            destination: target.clone(),
            mode: suwop_core::query::CopyMode::NewOnly,
        },
    )?;
    assert_eq!(core.view().error, None);
    let key = original.key.clone();
    core.catalog
        .write(|tx| {
            let scope = tx.scope(Provider::Apple, "apple")?;
            tx.upsert_assets(scope, &[original], suwop_repository::Upsert::Verified)?;
            tx.set_apple_gate(true)
        })
        .map_err(|e| e.to_string())?;
    shell.run(
        &core,
        Event::CopyNext {
            keys: vec![key],
            destination: target,
            repair: None,
            id: "copy".into(),
            now: 100.0,
        },
    )?;
    assert_eq!(core.view().error, None);
    assert_eq!(shell.posts, 1);
    Ok(())
}
