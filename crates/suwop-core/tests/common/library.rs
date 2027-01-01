use crux_core::App;
use serde_json::Value;
use std::sync::Arc;
use suwop_core::{
    albums::{CollectionKind, StoredCollection},
    browser::GalleryDestinationKey,
    domain::Provider,
    query::{AlbumMembers, Albums, CollectionPage, LibrarySummary, TrashPage, TrashSummary},
};
use suwop_core::{
    app::{Effect, Event, Model, ShellOperation, ShellResponse, Suwop},
    query::{Catalog, StoreError, TilePage},
    session::SessionSnapshot,
};

pub(super) struct TestLibrary {
    pub catalog: Arc<Catalog>,
    pub model: Model,
}
impl TestLibrary {
    pub fn new() -> Result<Self, StoreError> {
        Catalog::open_temp().map(Self::with_catalog)
    }
    pub fn open(root: &std::path::Path) -> Result<Self, StoreError> {
        Catalog::open(root).map(Self::with_catalog)
    }
    fn with_catalog(catalog: Arc<Catalog>) -> Self {
        let mut model = Model::with_catalog(catalog.clone());
        model.ready = true;
        if matches!(catalog.read(|tx| tx.kv::<String>("apple.scope")), Ok(None)) {
            assert!(
                catalog
                    .write(|tx| tx.scope(Provider::Apple, "apple"))
                    .is_ok()
            );
        }
        Self { catalog, model }
    }
    pub fn gallery(&self) -> Result<TilePage, StoreError> {
        super::queries::page(
            &self.catalog,
            &SessionSnapshot::from_model(&self.model),
            suwop_core::browser::BrowserOptions::default(),
        )
    }
    pub fn refresh(
        &mut self,
        mut shell: impl FnMut(ShellOperation) -> Result<Value, String>,
    ) -> Result<(), String> {
        self.refresh_observed(|op, _| shell(op))
    }
    pub fn refresh_observed(
        &mut self,
        shell: impl FnMut(ShellOperation, &Model) -> Result<Value, String>,
    ) -> Result<(), String> {
        self.run(
            Event::Refresh {
                permission: false,
                now: 10.,
                time_zone: None,
            },
            shell,
        )
    }
    pub fn run(
        &mut self,
        event: Event,
        mut shell: impl FnMut(ShellOperation, &Model) -> Result<Value, String>,
    ) -> Result<(), String> {
        let mut command = Suwop.update(event, &mut self.model);
        for _ in 0..100 {
            for event in command.events() {
                assert!(Suwop.update(event, &mut self.model).is_done());
            }
            if command.is_done() {
                assert!(!self.model.busy);
                return self.model.error.clone().map_or(Ok(()), Err);
            }
            for Effect::Io(mut request) in command.effects().collect::<Vec<_>>() {
                let value = shell(request.operation.clone(), &self.model)?;
                request
                    .resolve(ShellResponse {
                        value: Some(value),
                        error: None,
                    })
                    .map_err(|e| e.to_string())?;
            }
        }
        Err("workflow did not finish".into())
    }
}

#[test]
fn catalog_reopen_keeps_named_accounts_albums_and_trash_without_verification()
-> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join(format!(
        "suwop-7d-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    std::fs::create_dir(&root)?;
    let mut lib = TestLibrary::open(&root)?;
    let clipboard = super::edit_paste_workflow::clipboard()?;
    let mut rows = super::connections::library();
    rows.connection = None;
    let destination = GalleryDestinationKey {
        provider: Provider::Amazon,
        scope: rows.amazon_connections[1].scope.clone(),
    };
    let mut amazon = super::common::asset(Provider::Amazon, false);
    amazon.key.scope.clone_from(&destination.scope);
    let mut apple = super::common::asset(Provider::Apple, false);
    apple.key = super::albums::photo_key();
    lib.catalog.write(|tx| {
        tx.put_connections(&rows)?;
        tx.put_kv("edit.clipboard", &clipboard, None)?;
        for asset in [&apple, &amazon] {
            let id = tx.scope(asset.key.provider, &asset.key.scope)?;
            tx.upsert_assets(
                id,
                std::slice::from_ref(asset),
                suwop_repository::Upsert::Verified,
            )?;
        }
        tx.set_apple_gate(true)
    })?;
    lib.run(
        Event::ActivateAmazonConnection {
            scope: destination.scope.clone(),
        },
        |_, _| Err("unexpected effect".into()),
    )?;
    lib.run(
        Event::SetConnectionName {
            destination: destination.clone(),
            name: " Family ".into(),
        },
        |_, _| Err("unexpected effect".into()),
    )?;
    let key = load_albums(&mut lib, &apple)?;
    lib.model.session = Some(super::trash::session());
    let page =
        serde_json::json!({"assets":{"items":[super::trash::native(true)],"nextCursor":null}});
    lib.run(
        Event::RefreshTrash {
            now: 1_800_000_000.,
        },
        |op, _| match op {
            ShellOperation::Http(_) => Ok(serde_json::json!({"status":200,"body":page})),
            _ => Err("unexpected effect".into()),
        },
    )?;
    for reopened in [false, true] {
        if reopened {
            drop(lib);
            lib = TestLibrary::open(&root)?;
            lib.run(
                Event::Initialize {
                    scope: "different".into(),
                },
                |_, _| Ok(Value::Null),
            )?;
            check_reopened_roster(&lib, &destination)?;
        }
        lib.model.access.grant(&super::common::snapshot(
            apple.clone(),
            suwop_core::domain::ScanAccess::Full,
        ));
        check_pages(&lib, &key, &destination, reopened)?;
    }
    drop(lib);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

fn check_reopened_roster(
    lib: &TestLibrary,
    destination: &GalleryDestinationKey,
) -> Result<(), Box<dyn std::error::Error>> {
    let shell = Suwop.view(&lib.model);
    assert_eq!(shell.apple_scope, "apple");
    assert_eq!(
        shell
            .edit_clipboard
            .as_ref()
            .ok_or("clipboard")?
            .transform
            .color
            .exposure,
        120
    );
    assert_eq!(
        shell.amazon_connection.as_ref().ok_or("active")?.scope,
        destination.scope
    );
    assert_eq!(shell.immich_connections.len(), 2);
    Ok(())
}

fn load_albums(
    lib: &mut TestLibrary,
    apple: &suwop_core::domain::StoredAsset,
) -> Result<suwop_core::albums::AlbumKey, String> {
    let mut snapshot = super::albums::snapshot();
    let album = &mut snapshot.albums[0];
    let key = album.key.clone();
    album.members = (0..512)
        .map(|i| suwop_core::domain::AssetKey {
            asset_id: i.to_string(),
            ..apple.key.clone()
        })
        .collect();
    album.members.push(apple.key.clone());
    snapshot.collections.push(StoredCollection {
        key: key.clone(),
        title: album.title.clone(),
        kind: CollectionKind::Album,
        parent: None,
        children: vec![],
        abilities: vec![],
        date_order: None,
        explanation: None,
        external_url: None,
    });
    lib.run(Event::RefreshAlbums, |op, _| match op {
        ShellOperation::AppleAlbums { .. } => {
            serde_json::to_value(&snapshot).map_err(|e| e.to_string())
        }
        _ => Err("unexpected effect".into()),
    })?;
    Ok(key)
}
fn check_pages(
    lib: &TestLibrary,
    key: &suwop_core::albums::AlbumKey,
    destination: &GalleryDestinationKey,
    reopened: bool,
) -> Result<(), StoreError> {
    let s = SessionSnapshot::from_model(&lib.model);
    lib.catalog.read(|tx| {
        assert!(
            (LibrarySummary {})
                .read(tx, &s, 0)?
                .destinations
                .iter()
                .any(|d| &d.key == destination && d.label.as_deref() == Some("Family"))
        );
        let albums = Albums {
            key: None,
            after: None,
            limit: 10,
            sort: None,
        }
        .read(tx, &s, 0)?;
        assert_eq!(albums[0].key, *key);
        assert_eq!(albums[0].visible_count, u32::from(!reopened));
        assert_eq!(albums[0].cover.is_some(), !reopened);
        assert_eq!(albums[0].full_access, !reopened);
        let members = AlbumMembers {
            photo_id: None,
            key: key.clone(),
            after: None,
            limit: 10,
        }
        .read(tx, &s, 0)?;
        if reopened {
            assert!(members.is_empty());
        } else {
            assert_eq!(members[0].ordinal, 512);
        }
        assert_eq!(
            (CollectionPage {
                scope: GalleryDestinationKey {
                    provider: Provider::Apple,
                    scope: "apple".into()
                },
                parent: None,
                after: None,
                limit: 10
            })
            .read(tx, &s, 0)?[0]
                .collection
                .key,
            *key
        );
        assert_eq!(
            (TrashSummary {}).read(tx, &s, 0)?.verified.is_some(),
            !reopened
        );
        let trash = (TrashPage {
            scope: GalleryDestinationKey {
                provider: Provider::Immich,
                scope: "remote".into(),
            },
            after: None,
            limit: 10,
        })
        .read(tx, &s, 0)?;
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].verified, !reopened);
        Ok(())
    })
}

#[test]
fn apple_change_requires_a_new_album_read_even_after_asset_access_returns()
-> Result<(), Box<dyn std::error::Error>> {
    let mut lib = TestLibrary::new()?;
    let mut apple = super::common::asset(Provider::Apple, false);
    apple.key = super::albums::photo_key();
    let snapshot = super::common::snapshot(apple.clone(), suwop_core::domain::ScanAccess::Full);
    lib.catalog.write(|tx| {
        let id = tx.scope(Provider::Apple, "apple")?;
        tx.upsert_assets(id, &snapshot.assets, suwop_repository::Upsert::Verified)?;
        tx.set_apple_gate(true)
    })?;
    lib.model.access.grant(&snapshot);
    let key = load_albums(&mut lib, &apple)?;
    let members = |lib: &TestLibrary| {
        let session = SessionSnapshot::from_model(&lib.model);
        lib.catalog.read(|tx| {
            AlbumMembers {
                photo_id: None,
                key: key.clone(),
                after: None,
                limit: 1,
            }
            .read(tx, &session, 0)
        })
    };
    assert_eq!(members(&lib)?[0].key, apple.key);
    lib.run(Event::AppleChanged, |_, _| Err("unexpected effect".into()))?;
    lib.model.access.grant(&snapshot);
    assert!(members(&lib)?.is_empty());
    load_albums(&mut lib, &apple)?;
    assert_eq!(members(&lib)?[0].key, apple.key);
    Ok(())
}

#[test]
fn pending_trash_queries_follow_stages_fences_and_the_apple_gate()
-> Result<(), Box<dyn std::error::Error>> {
    use suwop_repository::fences::FenceKind;
    let lib = TestLibrary::new()?;
    let data = suwop_core::synthetic::generate(246, 20);
    let apple = &data.pending_apple_trash[0];
    let remote = &data.pending_trash[0];
    lib.catalog.persist_stage(apple, None)?.authorize(apple)?;
    lib.catalog.persist_stage(remote, None)?.authorize(remote)?;
    for granted in [false, true] {
        if granted {
            lib.model.access.grant(&super::common::snapshot(
                apple.assets[0].clone(),
                suwop_core::domain::ScanAccess::Full,
            ));
        }
        let session = SessionSnapshot::from_model(&lib.model);
        lib.catalog.read(|tx| {
            let counts = (TrashSummary {}).read(tx, &session, 0)?;
            assert_eq!(
                (counts.pending, counts.pending_apple),
                (1, u32::from(granted))
            );
            for key in [&remote.assets[0].key, &apple.assets[0].key] {
                assert!(
                    tx.fences(std::slice::from_ref(key))?
                        .iter()
                        .any(|(_, kind)| *kind == FenceKind::TrashPending)
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}
