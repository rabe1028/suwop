use super::*;
use crate::{
    app::{CatalogFixture, Effect, Event, ShellResponse},
    browser::GalleryDestinationKey,
    domain::{LibrarySnapshot, ScanAccess},
    immich::{HttpResponse, Version},
    immich_locked::Secret,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

const OWNER_A: &str = "11111111-1111-4111-8111-111111111111";
const OWNER_B: &str = "22222222-2222-4222-8222-222222222222";
const ASSET: &str = "33333333-3333-4333-8333-333333333333";

fn remote_asset(owner: &str, favorite: bool) -> Value {
    json!({"id":ASSET,"ownerId":owner,"type":"IMAGE","originalFileName":"synthetic.jpg","checksum":"a".repeat(40),"fileCreatedAt":"2026-01-01T00:00:00Z","fileModifiedAt":"2026-01-01T00:00:00Z","updatedAt":"2026-01-01T00:00:00Z","isFavorite":favorite,"isOffline":false,"isTrashed":false,"visibility":"timeline","isEdited":false,"isExternal":false})
}

fn favorite_state() -> Result<CatalogFixture, String> {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    for (owner, scope) in [
        (OWNER_A, state.immich_connections[0].scope.clone()),
        (OWNER_B, b.scope.clone()),
    ] {
        let asset: crate::immich::Asset =
            serde_json::from_value(remote_asset(owner, false)).map_err(|e| e.to_string())?;
        state.snapshots.retain(|snapshot| snapshot.scope != scope);
        state.snapshots.push(LibrarySnapshot {
            provider: Provider::Immich,
            scope: scope.clone(),
            access: ScanAccess::Full,
            assets: vec![asset.record(&scope, None, None)],
            scanned_at: Some(1.0),
        });
    }
    state.immich_connections.push(b);
    Ok(state)
}

fn unregistered_catalog_state() -> CatalogFixture {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    state.connection = None;
    state.snapshots[0].scope = "unregistered".into();
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Immich,
        scope: b.scope.clone(),
        access: ScanAccess::Full,
        assets: vec![],
        scanned_at: Some(1.0),
    });
    state.immich_connections = vec![b.clone()];
    state.albums = ["unregistered", b.scope.as_str()]
        .into_iter()
        .map(|scope| crate::albums::AlbumSnapshot {
            provider: Provider::Immich,
            scope: scope.into(),
            albums: vec![],
            collections: vec![],
            access: ScanAccess::Full,
        })
        .collect();
    state.trash = Some(crate::trash::TrashSnapshot {
        scope: "unregistered".into(),
        items: vec![],
        verified: true,
    });
    state
        .protected_entries
        .push(crate::protection::PersistentProtectedEntry {
            id: "44444444-4444-4444-8444-444444444444".into(),
            key: crate::domain::AssetKey {
                provider: Provider::Immich,
                scope: "unregistered".into(),
                asset_id: ASSET.into(),
            },
        });
    state
}

fn entry(owner: &str, credential: &str) -> ImmichConnection {
    ImmichConnection {
        scope: format!("https://photos.example/api#{owner}"),
        settings: ConnectionSettings {
            address: "https://photos.example/api".into(),
            allow_http: false,
            credential_id: credential.into(),
        },
        version: Version {
            major: 3,
            minor: 2,
            patch: 0,
        },
    }
}

fn state() -> CatalogFixture {
    let a = entry(OWNER_A, "key-a");
    CatalogFixture {
        schema_version: crate::immich_live_writes::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        connection: Some(a.settings.clone()),
        snapshots: vec![LibrarySnapshot {
            provider: Provider::Immich,
            scope: a.scope.clone(),
            access: ScanAccess::Full,
            assets: vec![],
            scanned_at: Some(1.0),
        }],
        immich_connections: vec![a],
        ..CatalogFixture::default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fault {
    Save,
    IdentityB,
    ListingB,
    FavoriteB,
    RemoveFails,
}

#[derive(Default)]
struct Fake {
    effects: Vec<String>,
    requests: Vec<(String, String)>,
    faults: BTreeSet<Fault>,
    apple_assets: Vec<crate::domain::StoredAsset>,
    favorites: BTreeSet<String>,
    listed_owner: Option<&'static str>,
    generation: Option<Arc<std::sync::atomic::AtomicU64>>,
    statuses: Vec<String>,
    first_listing: Option<(Vec<String>, Vec<String>)>,
}

impl Fake {
    fn hear(&mut self, events: impl Iterator<Item = Event>) {
        self.statuses.extend(events.filter_map(|event| {
            if let Event::Progress { status, .. } = event {
                Some(status)
            } else {
                None
            }
        }));
    }
    fn watch_listing(
        &mut self,
        operation: &ShellOperation,
        store: &suwop_repository::Catalog,
    ) -> Result<(), String> {
        if self.first_listing.is_none()
            && matches!(operation, ShellOperation::Http(r) if r.url.ends_with("search/metadata"))
        {
            let saved = store
                .read(|tx| Ok(tx.connections::<CatalogFixture>()?.immich_connections))
                .map_err(|e| e.to_string())?;
            self.first_listing = Some((
                self.statuses.clone(),
                saved
                    .into_iter()
                    .map(|c| c.settings.credential_id)
                    .collect(),
            ));
        }
        Ok(())
    }
    fn answer(&mut self, operation: &ShellOperation) -> Result<Value, String> {
        match operation {
            ShellOperation::ReadCredential { account } => {
                self.effects.push(format!("read:{account}"));
                Ok(json!(account))
            }
            ShellOperation::SaveCredential { account, .. } => {
                self.effects.push(format!("save:{account}"));
                Ok(Value::Null)
            }
            ShellOperation::RemoveCredential { account } => {
                self.effects.push(format!("remove:{account}"));
                if self.faults.contains(&Fault::RemoveFails) {
                    Err("keychain unavailable".into())
                } else {
                    Ok(Value::Null)
                }
            }
            ShellOperation::AppleScanOpen { scope, .. } => Ok(json!(LibrarySnapshot {
                provider: Provider::Apple,
                scope: scope.clone(),
                assets: self.apple_assets.clone(),
                access: ScanAccess::Full,
                scanned_at: Some(2.0)
            })),
            ShellOperation::Http(request) => self.http(request),
            _ => Err(format!("unexpected effect: {operation:?}")),
        }
    }
    fn http(&mut self, request: &crate::immich::HttpRequest) -> Result<Value, String> {
        let credential = request
            .headers
            .get("x-api-key")
            .cloned()
            .unwrap_or_default();
        self.requests
            .push((request.url.clone(), credential.clone()));
        if let Some(generation) = &self.generation
            && request.url.contains(ASSET)
        {
            generation.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        if request.method == "PUT" {
            self.effects.push(format!("write:{credential}"));
            self.favorites.insert(credential.clone());
        }
        let body = if request.url.contains("/asset-files?") {
            json!([])
        } else if request.url.ends_with(&format!("assets/{ASSET}")) {
            remote_asset(
                if credential == "key-b" {
                    OWNER_B
                } else {
                    OWNER_A
                },
                self.favorites.contains(&credential),
            )
        } else if request.url.ends_with("server/version") {
            json!({"major":3,"minor":2,"patch":0})
        } else if request.url.ends_with("users/me") {
            json!({"id": if credential == "key-b" && !self.faults.contains(&Fault::IdentityB) { OWNER_B } else { OWNER_A }})
        } else if request.url.ends_with("search/metadata") {
            let items: Vec<Value> = self
                .listed_owner
                .map(|owner| remote_asset(owner, false))
                .into_iter()
                .collect();
            json!({"assets":{"items":items,"nextCursor":null}})
        } else {
            return Err(format!("unexpected HTTP route: {}", request.url));
        };
        let rejected = credential == "key-b"
            && (self.faults.contains(&Fault::FavoriteB) && request.method == "PUT"
                || self.faults.contains(&Fault::ListingB)
                    && request.url.ends_with("search/metadata"));
        let status = if rejected { 503 } else { 200 };
        Ok(json!(HttpResponse {
            status,
            body,
            path: None
        }))
    }
}

struct ResultRows {
    state: CatalogFixture,
    session: Option<Session>,
    error: Option<String>,
}
fn run(state: CatalogFixture, event: Event, fake: &mut Fake) -> Result<ResultRows, String> {
    let output = Arc::new(Mutex::new(None));
    let sink = output.clone();
    let generation = fake.generation.clone().unwrap_or_default();
    let fail_save = fake.faults.contains(&Fault::Save);
    let store = crate::session::temporary_catalog();
    let catalog = store.clone();
    let model = crate::app::Model::with_catalog(catalog.clone());
    state.install(&model).map_err(|_| "fixture")?;
    let access = model.access;
    for s in state.snapshots {
        access.grant(&s);
    }
    for album in &state.albums {
        access.grant_albums(album);
    }
    let grants = access.clone();
    let mut command = crux_core::Command::<Effect, Event>::new(move |ctx| async move {
        if fail_save {
            assert!(
                catalog
                    .fail_commit(
                        1,
                        suwop_repository::CommitError::Rejected(
                            suwop_repository::StoreError::Storage
                        )
                    )
                    .is_ok()
            );
        }
        let outcome = super::super::run_in_library(
            &ctx,
            event,
            super::super::Library {
                ready: true,
                catalog,
                session: None,
                access,
            },
            Arc::default(),
            BTreeSet::new(),
            generation,
        )
        .await;
        if let Ok(mut output) = sink.lock() {
            *output = Some(outcome);
        }
    });
    for _ in 0..100 {
        let effects: Vec<_> = command.effects().collect();
        fake.hear(command.events());
        if effects.is_empty() {
            break;
        }
        for Effect::Io(mut effect) in effects {
            if let ShellOperation::RemoveCredential { account } = &effect.operation {
                assert!(
                    store
                        .read(|tx| Ok(!tx
                            .connections::<CatalogFixture>()?
                            .immich_connections
                            .iter()
                            .any(|c| &c.settings.credential_id == account)))
                        .map_err(|e| e.to_string())?
                );
            }
            fake.watch_listing(&effect.operation, &store)?;
            let result = fake.answer(&effect.operation);
            let response = match result {
                Ok(value) => ShellResponse {
                    value: Some(value),
                    error: None,
                },
                Err(error) => ShellResponse {
                    value: None,
                    error: Some(error.into()),
                },
            };
            effect
                .resolve(response)
                .map_err(|_| "effect resolution failed")?;
        }
    }
    let outcome = output
        .lock()
        .map_err(|_| "output lock")?
        .take()
        .ok_or("workflow did not finish")?;
    let state = crate::session::inspect(&store, &grants).map_err(|e| e.to_string())?;
    Ok(ResultRows {
        state,
        error: outcome.error,
        session: outcome.session,
    })
}

fn add(settings: ConnectionSettings, key: &str) -> Event {
    Event::AddImmichConnection {
        settings,
        key: Secret(key.into()),
        now: 2.0,
    }
}

fn configure(id: &str) -> Event {
    Event::Configure {
        address: "https://photos.example/api".into(),
        key: Secret(id.into()),
        allow_http: false,
        id: id.into(),
        now: 2.0,
    }
}

fn active_credential(output: &ResultRows) -> Option<&str> {
    output
        .state
        .connection
        .as_ref()
        .map(|c| c.credential_id.as_str())
}

#[test]
fn adding_an_account_retains_existing_credentials_and_both_scoped_catalogs() -> Result<(), String> {
    let b = entry(OWNER_B, "key-b");
    let mut fake = Fake::default();
    let output = run(state(), add(b.settings, "key-b"), &mut fake)?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert_eq!(output.state.immich_connections.len(), 2);
    assert_eq!(active_credential(&output), Some("key-a"));
    assert_eq!(
        output
            .state
            .snapshots
            .iter()
            .filter(|s| s.provider == Provider::Immich && s.access == ScanAccess::Full)
            .count(),
        2
    );
    assert!(!fake.effects.iter().any(|e| e.starts_with("remove:")));
    assert!(
        fake.requests
            .iter()
            .any(|(url, key)| url.ends_with("search/metadata") && key == "key-a")
    );
    assert!(
        fake.requests
            .iter()
            .any(|(url, key)| url.ends_with("search/metadata") && key == "key-b")
    );
    Ok(())
}

#[test]
fn a_saved_connection_is_told_before_its_photos_are_listed() -> Result<(), String> {
    for (event, credential) in [
        (add(entry(OWNER_B, "key-b").settings, "key-b"), "key-b"),
        (configure("key-a2"), "key-a2"),
    ] {
        let mut fake = Fake::default();
        let output = run(state(), event, &mut fake)?;
        assert!(output.error.is_none(), "{:?}", output.error);
        let (statuses, saved) = fake.first_listing.ok_or("no listing")?;
        assert_eq!(
            statuses.first().map(String::as_str),
            Some("接続を保存しました。"),
            "{credential}"
        );
        assert!(saved.iter().any(|id| id == credential), "{saved:?}");
    }
    Ok(())
}

#[test]
fn a_connection_that_was_not_saved_is_not_told() -> Result<(), String> {
    for event in [
        add(entry(OWNER_B, "key-b").settings, "key-b"),
        configure("key-a2"),
    ] {
        let mut fake = Fake {
            faults: [Fault::Save].into(),
            ..Fake::default()
        };
        let output = run(state(), event, &mut fake)?;
        assert!(output.error.is_some());
        assert_eq!(fake.statuses, Vec::<String>::new());
    }
    Ok(())
}

#[test]
fn the_first_added_account_becomes_active() -> Result<(), String> {
    let mut before = state();
    before.connection = None;
    before.immich_connections.clear();
    before.snapshots.clear();
    let a = entry(OWNER_A, "key-a");
    let mut fake = Fake::default();
    let output = run(before, add(a.settings, "key-a"), &mut fake)?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert_eq!(active_credential(&output), Some("key-a"));
    assert_eq!(output.state.immich_connections.len(), 1);
    crate::connections::validate_roster(&(&output.state).into())?;
    Ok(())
}

#[test]
fn reused_credential_ids_and_blank_keys_are_rejected_before_any_effect() -> Result<(), String> {
    let a = entry(OWNER_A, "key-a");
    let b = entry(OWNER_B, "key-b");
    let mut state = state();
    state.immich_connections.push(b.clone());
    for (settings, key) in [
        (a.settings.clone(), "key-a"),
        (b.settings.clone(), "key-b"),
        (entry(OWNER_B, "key-new").settings, "  "),
    ] {
        let mut fake = Fake::default();
        let output = run(state.clone(), add(settings, key), &mut fake)?;
        assert!(output.error.is_some());
        assert!(fake.effects.is_empty(), "{:?}", fake.effects);
        assert_eq!(fake.requests, Vec::<(String, String)>::new());
    }
    let mut fake = Fake::default();
    let output = run(state, configure("key-b"), &mut fake)?;
    assert!(output.error.is_some());
    assert_eq!(fake.effects, Vec::<String>::new());
    assert_eq!(fake.requests, Vec::<(String, String)>::new());
    Ok(())
}

#[test]
fn changed_credential_identity_stops_before_any_account_content_request() -> Result<(), String> {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    state.immich_connections.push(b.clone());
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::IdentityB]),
        ..Fake::default()
    };
    let output = run(
        state,
        Event::ActivateImmichConnection { scope: b.scope },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(active_credential(&output), Some("key-a"));
    assert!(
        fake.requests
            .iter()
            .all(|(url, _)| url.ends_with("server/version") || url.ends_with("users/me"))
    );
    assert!(
        !fake
            .effects
            .iter()
            .any(|e| e == "persist" || e.starts_with("remove:"))
    );
    Ok(())
}

#[test]
fn activating_a_registered_account_selects_it_and_drops_the_previous_trash() -> Result<(), String> {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    state.immich_connections.push(b.clone());
    state.trash = Some(crate::trash::TrashSnapshot {
        scope: state.immich_connections[0].scope.clone(),
        items: vec![],
        verified: true,
    });
    let mut fake = Fake::default();
    let output = run(
        state,
        Event::ActivateImmichConnection {
            scope: b.scope.clone(),
        },
        &mut fake,
    )?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert_eq!(active_credential(&output), Some("key-b"));
    assert!(
        output
            .state
            .trash
            .as_ref()
            .is_none_or(|trash| !trash.verified
                && trash.items.is_empty()
                && trash.scope != b.scope)
    );
    assert_eq!(output.session.map(|s| s.scope), Some(b.scope));
    assert!(!fake.effects.iter().any(|e| e.starts_with("remove:")));
    crate::connections::validate_roster(&(&output.state).into())?;
    Ok(())
}

#[test]
fn activating_an_unregistered_account_is_rejected() -> Result<(), String> {
    let mut fake = Fake::default();
    let output = run(
        state(),
        Event::ActivateImmichConnection {
            scope: entry(OWNER_B, "key-b").scope,
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(active_credential(&output), Some("key-a"));
    assert_eq!(fake.requests, Vec::<(String, String)>::new());
    assert!(!fake.effects.iter().any(|e| e == "persist"));
    Ok(())
}

#[test]
fn failed_disconnect_preserves_catalog_and_never_removes_credentials() -> Result<(), String> {
    let before = state();
    let scope = before.immich_connections[0].scope.clone();
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::Save]),
        ..Fake::default()
    };
    let output = run(
        before,
        Event::DisconnectImmichConnection { scope },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(output.state.immich_connections.len(), 1);
    assert_eq!(output.state.snapshots.len(), 1);
    assert!(output.state.connection.is_some());
    assert!(!fake.effects.iter().any(|e| e.starts_with("remove:")));
    Ok(())
}

#[test]
fn disconnecting_a_secondary_account_keeps_the_active_one_and_removes_only_its_credential()
-> Result<(), String> {
    let mut state = favorite_state()?;
    let b = entry(OWNER_B, "key-b");
    state
        .connection_names
        .push(crate::connections::ConnectionName {
            key: GalleryDestinationKey {
                provider: Provider::Immich,
                scope: b.scope.clone(),
            },
            name: "Family".into(),
        });
    let mut fake = Fake::default();
    let output = run(
        state,
        Event::DisconnectImmichConnection {
            scope: b.scope.clone(),
        },
        &mut fake,
    )?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert_eq!(active_credential(&output), Some("key-a"));
    assert_eq!(output.state.immich_connections.len(), 1);
    assert!(output.state.snapshots.iter().all(|s| s.scope != b.scope));
    assert!(output.state.connection_names.is_empty());
    assert_eq!(fake.effects, ["remove:key-b"]);
    Ok(())
}

#[test]
fn disconnecting_the_active_account_clears_the_selection() -> Result<(), String> {
    let mut state = favorite_state()?;
    state.trash = Some(crate::trash::TrashSnapshot {
        scope: state.immich_connections[0].scope.clone(),
        items: vec![],
        verified: true,
    });
    let mut fake = Fake::default();
    let output = run(state, Event::Disconnect, &mut fake)?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert!(output.state.connection.is_none());
    assert!(output.session.is_none());
    assert!(output.state.trash.is_none());
    assert_eq!(output.state.immich_connections.len(), 1);
    assert_eq!(
        output.state.immich_connections[0].settings.credential_id,
        "key-b"
    );
    assert!(fake.effects.iter().any(|e| e == "remove:key-a"));
    assert!(!fake.effects.iter().any(|e| e == "remove:key-b"));
    crate::connections::validate_roster(&(&output.state).into())?;
    Ok(())
}

#[test]
fn disconnecting_an_unregistered_account_is_rejected() -> Result<(), String> {
    let mut fake = Fake::default();
    let output = run(
        state(),
        Event::DisconnectImmichConnection {
            scope: entry(OWNER_B, "key-b").scope,
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(output.state.immich_connections.len(), 1);
    assert_eq!(fake.effects, Vec::<String>::new());
    Ok(())
}

#[test]
fn explicit_replacement_keeps_other_accounts_and_removes_old_key_only_after_save()
-> Result<(), String> {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    state.immich_connections.push(b.clone());
    let mut fake = Fake::default();
    let output = run(state, configure("key-c"), &mut fake)?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert_eq!(output.state.immich_connections.len(), 2);
    assert!(
        output
            .state
            .immich_connections
            .iter()
            .any(|c| c.scope == b.scope && c.settings.credential_id == "key-b")
    );
    assert_eq!(active_credential(&output), Some("key-c"));
    assert!(fake.effects.iter().any(|e| e == "remove:key-a"));
    assert!(!fake.effects.iter().any(|e| e == "remove:key-b"));
    crate::connections::validate_roster(&(&output.state).into())?;
    Ok(())
}

#[test]
fn uncertain_configuration_save_keeps_both_credentials() -> Result<(), String> {
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::Save]),
        ..Fake::default()
    };
    let output = run(state(), configure("key-c"), &mut fake)?;
    assert!(output.error.is_some());
    assert_eq!(active_credential(&output), Some("key-a"));
    assert!(fake.effects.iter().any(|e| e == "save:key-c"));
    assert!(!fake.effects.iter().any(|e| e.starts_with("remove:")));
    Ok(())
}

#[test]
fn uncertain_add_save_keeps_the_new_credential() -> Result<(), String> {
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::Save]),
        ..Fake::default()
    };
    let output = run(
        state(),
        add(entry(OWNER_B, "key-b").settings, "key-b"),
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(output.state.immich_connections.len(), 1);
    assert!(fake.effects.iter().any(|e| e == "save:key-b"));
    assert!(!fake.effects.iter().any(|e| e.starts_with("remove:")));
    Ok(())
}

#[test]
fn scoped_refresh_failure_does_not_revoke_another_account() -> Result<(), String> {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Immich,
        scope: b.scope.clone(),
        assets: vec![],
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
    });
    state.immich_connections.push(b.clone());
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::ListingB]),
        ..Fake::default()
    };
    let output = run(
        state,
        Event::Refresh {
            permission: false,
            now: 2.0,
            time_zone: None,
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(
        output
            .state
            .snapshots
            .iter()
            .find(|s| s.scope == b.scope)
            .map(|s| s.access),
        Some(ScanAccess::Unavailable)
    );
    assert_eq!(
        output
            .state
            .snapshots
            .iter()
            .find(|s| s.scope.ends_with(OWNER_A))
            .map(|s| s.access),
        Some(ScanAccess::Full)
    );
    Ok(())
}

#[test]
fn refresh_of_a_failed_identity_invalidates_only_that_account_without_listing_it()
-> Result<(), String> {
    let mut state = state();
    let b = entry(OWNER_B, "key-b");
    state.snapshots.push(LibrarySnapshot {
        provider: Provider::Immich,
        scope: b.scope.clone(),
        assets: vec![],
        access: ScanAccess::Full,
        scanned_at: Some(1.0),
    });
    state.immich_connections.push(b.clone());
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::IdentityB]),
        ..Fake::default()
    };
    let output = run(
        state,
        Event::Refresh {
            permission: false,
            now: 2.0,
            time_zone: None,
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert!(
        !fake
            .requests
            .iter()
            .any(|(url, key)| url.ends_with("search/metadata") && key == "key-b")
    );
    assert_eq!(
        output
            .state
            .snapshots
            .iter()
            .find(|s| s.scope == b.scope)
            .map(|s| s.access),
        Some(ScanAccess::Unavailable)
    );
    Ok(())
}

#[test]
fn first_failed_inventory_retains_a_registered_unknown_scope_and_cannot_claim_apple_only()
-> Result<(), String> {
    let state = state();
    let b = entry(OWNER_B, "key-b");
    let native: crate::immich::Asset =
        serde_json::from_value(remote_asset(OWNER_A, false)).map_err(|error| error.to_string())?;
    let mut apple = native.record("apple", None, None);
    apple.key.provider = Provider::Apple;
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::ListingB]),
        apple_assets: vec![apple],
        ..Fake::default()
    };
    assert!(
        !state
            .snapshots
            .iter()
            .any(|snapshot| snapshot.scope == b.scope)
    );
    let output = run(state, add(b.settings, "key-b"), &mut fake)?;
    assert!(output.error.is_some());
    let b_snapshot = output
        .state
        .snapshots
        .iter()
        .find(|snapshot| snapshot.scope == b.scope)
        .ok_or("unknown B inventory missing")?;
    assert_eq!(b_snapshot.access, ScanAccess::Unavailable);
    assert_eq!(b_snapshot.assets.len(), 0);
    assert!(b_snapshot.scanned_at.is_none());
    assert!(
        output
            .state
            .immich_connections
            .iter()
            .any(|connection| connection.scope == b.scope)
    );
    assert_eq!(
        output
            .state
            .snapshots
            .iter()
            .find(|snapshot| snapshot.scope.ends_with(OWNER_A))
            .map(|snapshot| snapshot.access),
        Some(ScanAccess::Full)
    );
    let photos = crate::domain::catalog(&output.state.snapshots, &output.state.receipts);
    assert_eq!(photos.len(), 1);
    assert_eq!(photos[0].presence, crate::domain::Presence::Unverified);
    assert!(
        photos[0]
            .assets
            .iter()
            .all(|asset| asset.key.provider == Provider::Apple)
    );
    Ok(())
}

#[test]
fn favorites_with_the_same_asset_id_route_each_account_and_invalidate_only_the_failed_scope()
-> Result<(), String> {
    let state = favorite_state()?;
    let keys = state
        .snapshots
        .iter()
        .flat_map(|s| &s.assets)
        .map(|a| a.key.clone())
        .collect();
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::FavoriteB]),
        ..Fake::default()
    };
    let output = run(
        state,
        Event::SetFavorite {
            keys,
            value: true,
            expected_apple: vec![],
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(
        fake.effects
            .iter()
            .filter(|e| e.as_str() == "write:key-a")
            .count(),
        1
    );
    assert_eq!(
        fake.effects
            .iter()
            .filter(|e| e.as_str() == "write:key-b")
            .count(),
        1
    );
    let a = output
        .state
        .snapshots
        .iter()
        .find(|s| s.scope.ends_with(OWNER_A))
        .ok_or("A snapshot")?;
    let b = output
        .state
        .snapshots
        .iter()
        .find(|s| s.scope.ends_with(OWNER_B))
        .ok_or("B snapshot")?;
    assert_eq!(a.access, ScanAccess::Full);
    assert!(a.assets[0].is_favorite);
    assert_eq!(b.access, ScanAccess::Unavailable);
    Ok(())
}

#[test]
fn favorites_authenticate_every_selected_account_before_the_first_write() -> Result<(), String> {
    let state = favorite_state()?;
    let keys = state
        .snapshots
        .iter()
        .flat_map(|s| &s.assets)
        .map(|a| a.key.clone())
        .collect();
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::IdentityB]),
        ..Fake::default()
    };
    let output = run(
        state,
        Event::SetFavorite {
            keys,
            value: true,
            expected_apple: vec![],
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert!(!fake.effects.iter().any(|e| e.starts_with("write:")));
    Ok(())
}

#[test]
fn favorites_of_an_unregistered_account_are_rejected_before_any_write() -> Result<(), String> {
    let mut state = favorite_state()?;
    state
        .immich_connections
        .retain(|c| c.settings.credential_id != "key-b");
    let keys = state
        .snapshots
        .iter()
        .flat_map(|s| &s.assets)
        .map(|a| a.key.clone())
        .collect();
    let mut fake = Fake::default();
    let output = run(
        state,
        Event::SetFavorite {
            keys,
            value: true,
            expected_apple: vec![],
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert!(!fake.effects.iter().any(|e| e.starts_with("write:")));
    Ok(())
}

#[test]
fn disconnect_without_an_active_account_removes_only_unregistered_caches_and_restores_them_on_save_failure()
-> Result<(), String> {
    let state = unregistered_catalog_state();
    let b_scope = state.immich_connections[0].scope.clone();
    let before = serde_json::to_value(&state).map_err(|error| error.to_string())?;
    let mut failure = Fake {
        faults: BTreeSet::from([Fault::Save]),
        ..Fake::default()
    };
    let failed = run(state.clone(), Event::Disconnect, &mut failure)?;
    assert!(failed.error.is_some());
    assert_eq!(
        serde_json::to_value(&failed.state).map_err(|error| error.to_string())?,
        before
    );
    let mut fake = Fake::default();
    let output = run(state, Event::Disconnect, &mut fake)?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert!(output.state.connection.is_none());
    assert_eq!(output.state.immich_connections.len(), 1);
    assert_eq!(output.state.snapshots.len(), 1);
    assert_eq!(output.state.snapshots[0].scope, b_scope);
    assert_eq!(output.state.albums.len(), 1);
    assert_eq!(output.state.albums[0].scope, b_scope);
    assert!(output.state.trash.is_none());
    assert_eq!(output.state.protected_entries.len(), 1);
    assert!(!fake.effects.iter().any(|e| e.starts_with("remove:")));
    Ok(())
}

#[test]
fn replacement_preserves_registered_sibling_caches_and_journals() -> Result<(), String> {
    let mut state = unregistered_catalog_state();
    let b_scope = state.immich_connections[0].scope.clone();
    state
        .trash
        .as_mut()
        .ok_or("trash")?
        .scope
        .clone_from(&b_scope);
    let mut fake = Fake::default();
    let output = run(state, configure("key-c"), &mut fake)?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert!(
        output
            .state
            .snapshots
            .iter()
            .all(|snapshot| snapshot.scope != "unregistered")
    );
    assert_eq!(output.state.albums.len(), 1);
    assert_eq!(output.state.albums[0].scope, b_scope);
    assert_eq!(
        output
            .state
            .trash
            .as_ref()
            .map(|trash| trash.scope.as_str()),
        Some(b_scope.as_str())
    );
    assert_eq!(output.state.protected_entries.len(), 1);
    assert!(
        output
            .state
            .immich_connections
            .iter()
            .any(|connection| connection.scope == b_scope)
    );
    assert!(!fake.effects.iter().any(|effect| effect == "remove:key-b"));
    Ok(())
}

#[test]
fn refresh_forgets_unregistered_catalogs_once_an_account_is_registered() -> Result<(), String> {
    let mut state = unregistered_catalog_state();
    let b_scope = state.immich_connections[0].scope.clone();
    state.trash = None;
    let mut fake = Fake::default();
    let output = run(
        state,
        Event::Refresh {
            permission: false,
            now: 2.0,
            time_zone: None,
        },
        &mut fake,
    )?;
    assert!(output.error.is_none(), "{:?}", output.error);
    assert!(
        output
            .state
            .snapshots
            .iter()
            .filter(|s| s.provider == Provider::Immich)
            .all(|s| s.scope == b_scope)
    );
    assert!(output.state.albums.iter().all(|s| s.scope == b_scope));
    Ok(())
}

fn name_event(scope: &str, name: &str) -> Event {
    Event::SetConnectionName {
        destination: GalleryDestinationKey {
            provider: Provider::Immich,
            scope: scope.into(),
        },
        name: name.into(),
    }
}

#[test]
fn connection_names_are_trimmed_replaced_and_cleared_by_an_empty_name() -> Result<(), String> {
    let state = state();
    let scope = state.immich_connections[0].scope.clone();
    let mut fake = Fake::default();
    let named = run(state, name_event(&scope, "  Family  "), &mut fake)?;
    assert!(named.error.is_none(), "{:?}", named.error);
    assert_eq!(named.state.connection_names.len(), 1);
    assert_eq!(named.state.connection_names[0].name, "Family");
    let renamed = run(named.state, name_event(&scope, "Work"), &mut fake)?;
    assert_eq!(renamed.state.connection_names.len(), 1);
    assert_eq!(renamed.state.connection_names[0].name, "Work");
    let cleared = run(renamed.state, name_event(&scope, "  "), &mut fake)?;
    assert!(cleared.error.is_none(), "{:?}", cleared.error);
    assert!(cleared.state.connection_names.is_empty());
    Ok(())
}

#[test]
fn invalid_connection_names_and_unconnected_accounts_are_rejected_without_a_save()
-> Result<(), String> {
    let state = state();
    let scope = state.immich_connections[0].scope.clone();
    let cases = [
        (scope.clone(), "x".repeat(61)),
        (scope.clone(), "tab\there".into()),
        (entry(OWNER_B, "key-b").scope, "Family".into()),
    ];
    for (scope, name) in cases {
        let mut fake = Fake::default();
        let output = run(state.clone(), name_event(&scope, &name), &mut fake)?;
        assert!(output.error.is_some());
        assert!(output.state.connection_names.is_empty());
        assert_eq!(fake.effects, Vec::<String>::new());
    }
    let mut fake = Fake::default();
    let output = run(
        state.clone(),
        name_event(&scope, &"x".repeat(60)),
        &mut fake,
    )?;
    assert!(output.error.is_none(), "{:?}", output.error);
    let apple = Event::SetConnectionName {
        destination: GalleryDestinationKey {
            provider: Provider::Apple,
            scope: "apple".into(),
        },
        name: "Phone".into(),
    };
    let mut fake = Fake::default();
    assert!(run(state, apple, &mut fake)?.error.is_some());
    Ok(())
}

#[test]
fn a_failed_name_save_restores_the_previous_names() -> Result<(), String> {
    let state = state();
    let scope = state.immich_connections[0].scope.clone();
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::Save]),
        ..Fake::default()
    };
    let output = run(state, name_event(&scope, "Family"), &mut fake)?;
    assert!(output.error.is_some());
    assert!(output.state.connection_names.is_empty());
    Ok(())
}

#[test]
fn configure_rejects_a_key_that_authenticates_another_registered_account() -> Result<(), String> {
    let mut state = favorite_state()?;
    state
        .connection_names
        .push(crate::connections::ConnectionName {
            key: GalleryDestinationKey {
                provider: Provider::Immich,
                scope: state.immich_connections[0].scope.clone(),
            },
            name: "Home".into(),
        });
    let mut fake = Fake::default();
    let output = run(
        state.clone(),
        Event::Configure {
            address: "https://photos.example/api".into(),
            key: Secret("key-b".into()),
            allow_http: false,
            id: "key-new".into(),
            now: 2.0,
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    assert_eq!(active_credential(&output), Some("key-a"));
    assert_eq!(output.state.immich_connections.len(), 2);
    assert_eq!(output.state.connection_names.len(), 1);
    assert_eq!(output.state.snapshots.len(), state.snapshots.len());
    assert!(
        !fake
            .effects
            .iter()
            .any(|e| e == "persist" || e.starts_with("remove:") || e.starts_with("save:"))
    );
    Ok(())
}

#[test]
fn a_failed_scope_refresh_invalidates_every_unfinished_account() -> Result<(), String> {
    let state = favorite_state()?;
    let b_scope = state.immich_connections[1].scope.clone();
    let a_scope = state.immich_connections[0].scope.clone();
    let mut fake = Fake {
        listed_owner: Some(OWNER_A),
        generation: Some(Arc::default()),
        ..Fake::default()
    };
    let output = run(
        state,
        Event::Refresh {
            permission: false,
            now: 2.0,
            time_zone: None,
        },
        &mut fake,
    )?;
    assert!(output.error.is_some());
    for scope in [a_scope, b_scope] {
        assert_eq!(
            output
                .state
                .snapshots
                .iter()
                .find(|s| s.scope == scope)
                .map(|s| s.access),
            Some(ScanAccess::Unavailable),
            "{scope}"
        );
    }
    assert!(
        !fake
            .requests
            .iter()
            .any(|(url, key)| url.ends_with("search/metadata") && key == "key-b")
    );
    Ok(())
}

#[test]
fn a_newly_added_account_is_unavailable_until_its_listing_succeeds() -> Result<(), String> {
    let b = entry(OWNER_B, "key-b");
    let mut fake = Fake {
        faults: BTreeSet::from([Fault::ListingB]),
        ..Fake::default()
    };
    let first = run(state(), add(b.settings, "key-b"), &mut fake)?.state;
    let snapshot = first
        .snapshots
        .iter()
        .find(|s| s.scope == b.scope)
        .ok_or("placeholder")?;
    assert_eq!(snapshot.access, ScanAccess::Unavailable);
    assert_eq!(snapshot.assets.len(), 0);
    Ok(())
}

type ObserverCore = crux_core::Core<crate::app::Suwop>;

fn observer_core() -> Result<(ObserverCore, crate::session::SessionAccess), String> {
    let model = crate::app::Model {
        ready: true,
        ..Default::default()
    };
    state().install(&model).map_err(|_| "fixture")?;
    let grants = model.access.clone();
    Ok((crux_core::Core::new_with(crate::app::Suwop, model), grants))
}

#[test]
fn apple_observer_does_not_overlap_nested_refresh_or_lose_pending() -> Result<(), String> {
    for event in [
        configure("key-b"),
        add(entry(OWNER_B, "key-b").settings, "key-b"),
    ] {
        for early in [false, true] {
            let (core, grants) = observer_core()?;
            let mut fake = Fake::default();
            let mut remote = core.process_event(event.clone());
            let notice = || Event::AppleHistoryChanged { now: 3.0 };
            let mut held = core.process_event(notice());
            assert!(
                matches!(held.as_slice(),[Effect::Io(r)] if matches!(r.operation, ShellOperation::AppleScanOpen{..}))
            );
            assert!(core.process_event(notice()).is_empty());
            // The observer can finish either before or after the connection.
            assert!(core.process_event(Event::AppleAlbumsChanged).is_empty());
            let mut scans = 0;
            let mut albums = 0;
            let order = if early {
                [&mut held, &mut remote]
            } else {
                [&mut remote, &mut held]
            };
            for effects in order {
                while let Some(Effect::Io(mut request)) = effects.pop() {
                    if matches!(request.operation, ShellOperation::AppleScanOpen { .. }) {
                        assert!(
                            early || !core.view().busy,
                            "nested refresh started a second Apple cursor"
                        );
                        scans += 1;
                    }
                    let value = if matches!(request.operation, ShellOperation::AppleAlbums { .. }) {
                        albums += 1;
                        assert!(!core.view().busy);
                        json!({"provider":"apple","scope":"apple","albums":[],"collections":[],"access":"full"})
                    } else {
                        fake.answer(&request.operation)?
                    };
                    effects.extend(
                        core.resolve(
                            &mut request,
                            ShellResponse {
                                value: Some(value),
                                error: None,
                            },
                        )
                        .map_err(|e| e.to_string())?,
                    );
                }
            }
            assert_eq!(scans, 2);
            assert_eq!(albums, 1);
            assert!(core.view().error.is_none(), "{:?}", core.view().error);
            assert!(!grants.uncertain());
            assert_eq!(grants.access(Provider::Apple, "apple"), ScanAccess::Full);
        }
    }
    Ok(())
}

#[test]
fn apple_observer_retries_a_failed_read_once() -> Result<(), String> {
    let (core, _) = observer_core()?;
    let mut effects = core.process_event(Event::AppleHistoryChanged { now: 3.0 });
    for _ in 0..2 {
        let [Effect::Io(request)] = effects.as_mut_slice() else {
            return Err("missing Apple read".into());
        };
        assert!(matches!(
            request.operation,
            ShellOperation::AppleScanOpen { .. }
        ));
        effects = core
            .resolve(
                request,
                ShellResponse {
                    value: None,
                    error: Some("read failed".to_owned().into()),
                },
            )
            .map_err(|e| e.to_string())?;
    }
    assert!(effects.is_empty());
    assert!(core.view().error.is_some());
    Ok(())
}
