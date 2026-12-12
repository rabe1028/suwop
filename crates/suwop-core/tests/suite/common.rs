use super::fixtures::full_snapshot;
pub(super) use super::fixtures::stored_asset;
use suwop_core::domain::{
    AssetKey, LibrarySnapshot, PhotoResource, Provider, ResourceRole, ScanAccess, StoredAsset,
};

pub(super) const ID: &str = "11111111-1111-4111-8111-111111111111";
pub(super) const SHA: &str = "1111111111111111111111111111111111111111";

pub(super) fn asset(provider: Provider, is_favorite: bool) -> StoredAsset {
    StoredAsset {
        captured_at: Some(10.0),
        modified_at: Some(10.0),
        revision: "before".into(),
        resources: vec![PhotoResource {
            id: "original".into(),
            name: "photo.jpg".into(),
            role: ResourceRole::Image,
            sha1: Some(SHA.into()),
            bytes: Some(12),
        }],
        is_favorite,
        latitude: Some(1.0),
        longitude: Some(2.0),
        ..stored_asset(AssetKey {
            provider,
            scope: if provider == Provider::Apple {
                "apple"
            } else {
                "remote"
            }
            .into(),
            asset_id: ID.into(),
        })
    }
}

pub(super) fn snapshot(asset: StoredAsset, access: ScanAccess) -> LibrarySnapshot {
    let base = full_snapshot(asset.key.provider, asset.key.scope.clone(), 10.0);
    LibrarySnapshot {
        assets: vec![asset],
        access,
        ..base
    }
}

use std::sync::Arc;
use suwop_catalog::Catalog;
use suwop_core::app::{Model, SavedLibrary, Suwop};

pub(super) struct TestCore {
    core: crux_core::Core<Suwop>,
    pub commits: std::sync::Arc<std::sync::Mutex<Vec<SavedLibrary>>>,
    pub catalog: Arc<Catalog>,
    pub access: suwop_core::session::SessionAccess,
    pub apple_generation: Arc<std::sync::atomic::AtomicU64>,
}
impl std::ops::Deref for TestCore {
    type Target = crux_core::Core<Suwop>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}
impl TestCore {
    #[expect(clippy::expect_used, reason = "catalog fixture")]
    pub fn catalog_only(mut model: Model) -> Self {
        let state = std::mem::take(&mut model.state);
        let mut fixture = suwop_catalog::fixture::CatalogFixture::new();
        for s in &state.snapshots {
            fixture = fixture.snapshot(s.clone());
        }
        let catalog = fixture.build().expect("catalog");
        catalog
            .write(|tx| {
                tx.put_connections(&state)?;
                for op in &state.immich_visibility_operations {
                    tx.fixture_journal(op)?;
                }
                for entry in &state.protected_entries {
                    tx.fixture_journal(entry)?;
                }
                tx.set_apple_gate(true)
            })
            .expect("roster");
        let mut fresh = Model::with_catalog(catalog);
        fresh.ready = true;
        fresh.session = model.session;
        for s in &state.snapshots {
            fresh.access.grant(s);
        }
        Self::resume(Suwop, fresh)
    }
    #[expect(clippy::expect_used, reason = "fixture setup")]
    pub fn new_with(app: Suwop, model: Model) -> Self {
        grant_unique(&model);
        model
            .catalog
            .write(|tx| {
                tx.put_connections(&model.state)?;
                if let Some(clipboard)=&model.state.edit_clipboard {tx.put_kv("edit.clipboard",clipboard,None)?;}
                if let Some(trash)=&model.state.trash {
                    let scope=tx.scope(Provider::Immich,&trash.scope)?;
                    for item in &trash.items {tx.append_trash(scope,&item.identity.key.asset_id,item)?;}
                    if trash.verified{model.access.set_verified_trash(Some(trash.scope.clone()));}
                }
                for snapshot in &model.state.snapshots {
                    let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
                    tx.upsert_assets(scope, &snapshot.assets, suwop_catalog::Upsert::Verified)?;
                    if snapshot.provider == Provider::Apple {
                        tx.set_apple_gate(snapshot.access != ScanAccess::Unavailable)?;
                    }
                }
                if !model.state.apple_scope.is_empty() && tx.read().kv::<String>("apple.scope")?.is_none(){tx.put_kv("apple.scope",&model.state.apple_scope,None)?;}
                macro_rules! seed {($($field:ident),*)=>{$(for row in &model.state.$field{tx.fixture_journal(row)?;})*}}
                seed!(protected_entries,apple_visibility_operations,immich_visibility_operations,immich_live_operations,immich_live_unstarted_closures,upload_intents,pending_uploads,pending_edit_pastes,amazon_uploads,metadata_operations,external_imports,pending_trash,pending_apple_trash);
                for receipt in &model.state.receipts {
                    tx.fixture_receipt(receipt)?;
                }
                Ok(())
            })
            .expect("seed catalog");
        Self::resume(app, model)
    }
    #[expect(clippy::expect_used, reason = "fixture snapshot")]
    pub fn resume(app: Suwop, model: Model) -> Self {
        grant_unique(&model);
        let state = model.state.clone();
        let commits = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = commits.clone();
        let weak = Arc::downgrade(&model.catalog);
        suwop_catalog::fixture::on_journal_commit(move |c, family, phase| {
            if std::ptr::eq(c, weak.as_ptr()) {
                let mut snapshot = state.clone();
                read_journals(c, &mut snapshot).expect("read committed journals");
                if family == suwop_catalog::journal::JournalFamily::AppleTrash as i64 && phase < 0 {
                    for scope in &mut snapshot.snapshots {
                        scope.assets.retain(|a| {
                            c.read(|tx| tx.asset(&a.key))
                                .expect("read assets")
                                .is_some()
                        });
                    }
                }
                sink.lock().expect("journal snapshots").push(snapshot);
            }
        });
        Self {
            commits,
            catalog: model.catalog.clone(),
            access: model.access.clone(),
            apple_generation: model.apple_generation.clone(),
            core: crux_core::Core::new_with(app, model),
        }
    }
    pub fn commits(&self) -> Vec<SavedLibrary> {
        self.commits
            .lock()
            .map_or_default(|mut s| std::mem::take(&mut *s))
    }
    pub fn asset(
        &self,
        key: &suwop_core::domain::AssetKey,
    ) -> Result<suwop_core::domain::StoredAsset, String> {
        self.catalog
            .read(|tx| tx.asset(key))
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "missing asset".into())
    }
    pub fn reject_next_commit(&self) -> Result<(), String> {
        self.catalog
            .fail_commit(
                1,
                suwop_catalog::CommitError::Rejected(suwop_catalog::StoreError::Storage),
            )
            .map_err(|e| e.to_string())
    }
    pub fn reject(&self, f: suwop_catalog::journal::JournalFamily, n: usize) {
        suwop_catalog::fixture::fail_journal(
            &self.catalog,
            f,
            n,
            suwop_catalog::CommitError::Rejected(suwop_catalog::StoreError::Storage),
        );
    }
    pub fn require_stage<R: suwop_catalog::journal::JournalRecord>(
        &self,
        matches: impl Fn(&R) -> bool,
    ) {
        assert!(
            self.catalog
                .read(|tx| Ok(tx
                    .journal_in_flight::<R>()?
                    .iter()
                    .any(|r| matches(&r.value))))
                .unwrap_or(false),
            "missing committed {:?} stage",
            R::FAMILY
        );
    }
    pub fn receipt(&self, id: &str) -> Result<suwop_core::domain::TransferReceipt, String> {
        self.catalog
            .read(|tx| tx.receipt(id))
            .map_err(|e| e.to_string())?
            .map(|r| r.value)
            .ok_or_else(|| format!("missing receipt {id}"))
    }
}

pub(super) fn read_journals(
    c: &Catalog,
    s: &mut SavedLibrary,
) -> Result<(), suwop_catalog::StoreError> {
    c.read(|tx|{
        for snapshot in &mut s.snapshots{
            for a in &mut snapshot.assets{
                if let Some(current)=tx.asset(&a.key)?{*a=current;}
            }
        }
        macro_rules! read{($($field:ident),*)=>{$(s.$field=tx.journal_page(None,512)?.into_iter().map(|(_,row)|row.value).collect();)*}}
        read!(protected_entries,apple_visibility_operations,immich_visibility_operations,immich_live_operations,immich_live_unstarted_closures,upload_intents,pending_uploads,pending_edit_pastes,amazon_uploads,metadata_operations,external_imports,pending_trash,pending_apple_trash);
        Ok(())
    })
}

#[expect(clippy::expect_used, reason = "fixture setup")]
pub(super) fn seeded_test_core(app: Suwop, model: Model) -> TestCore {
    let s = &model.state;
    grant_unique(&model);
    model
        .catalog
        .write(|tx| {
            if !s.apple_scope.is_empty() && tx.read().kv::<String>("apple.scope")?.is_none() {
                tx.put_kv("apple.scope", &s.apple_scope, None)?;
            }
            tx.put_connections(s)?;
            for row in &s.protected_entries {
                tx.fixture_journal(row)?;
            }
            for snapshot in &s.snapshots {
                let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
                tx.upsert_assets(scope, &snapshot.assets, suwop_catalog::Upsert::Verified)?;
                if snapshot.provider == Provider::Apple {
                    tx.set_apple_gate(snapshot.access != ScanAccess::Unavailable)?;
                }
            }
            for row in &s.pending_apple_trash {
                tx.fixture_journal(row)?;
            }
            for row in &s.pending_trash {
                tx.fixture_journal(row)?;
            }
            Ok(())
        })
        .expect("seed workflow records");
    TestCore::resume(app, model)
}
pub(super) fn seeded_core(app: Suwop, model: Model) -> crux_core::Core<Suwop> {
    seeded_test_core(app, model).core
}

fn grant_unique(model: &Model) {
    for s in &model.state.snapshots {
        if model
            .state
            .snapshots
            .iter()
            .filter(|r| r.provider == s.provider && r.scope == s.scope)
            .count()
            == 1
            && s.assets
                .iter()
                .map(|a| &a.key)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == s.assets.len()
        {
            model.access.grant(s);
        }
    }
}

#[expect(clippy::expect_used, reason = "fixture")]
pub(super) fn preview_catalog(state: &SavedLibrary, key: &AssetKey) -> Arc<Catalog> {
    let c = Catalog::open_temp().expect("catalog");
    c.write(|tx| {
        tx.put_kv("apple.scope", &state.apple_scope, None)?;
        for s in &state.snapshots {
            let scope = tx.scope(s.provider, &s.scope)?;
            tx.upsert_assets(scope, &s.assets, suwop_catalog::Upsert::Verified)?;
        }
        tx.set_apple_gate(true)?;
        let pk = tx.read().asset_pk(key)?;
        tx.prefer_preview(pk)
    })
    .expect("preview");
    c
}
