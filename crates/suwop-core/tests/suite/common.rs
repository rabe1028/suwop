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

/// What the shell answers when asked to observe Apple photos whose display facts are unknown.
pub(super) fn described(assets: &[StoredAsset]) -> serde_json::Value {
    assets
        .iter()
        .map(|asset| serde_json::json!({ "asset": asset }))
        .collect()
}

use std::sync::Arc;
use suwop_core::app::{CatalogFixture, TestApp, TestLibrary};
use suwop_repository::Catalog;

pub(super) struct TestCore {
    core: crux_core::Core<TestApp>,
    pub commits: std::sync::Arc<std::sync::Mutex<Vec<CatalogFixture>>>,
    pub catalog: Arc<Catalog>,
    pub access: suwop_core::session::SessionAccess,
    pub apple_generation: Arc<std::sync::atomic::AtomicU64>,
}
impl std::ops::Deref for TestCore {
    type Target = crux_core::Core<TestApp>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}
impl TestCore {
    #[expect(clippy::expect_used, reason = "catalog fixture")]
    pub fn catalog_only(mut model: TestLibrary) -> Self {
        let state = std::mem::take(&mut model.state);
        let mut fixture = suwop_repository::fixture::CatalogFixture::new();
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
        let mut fresh = TestLibrary::with_catalog(catalog);
        fresh.ready = true;
        fresh.session = model.model.session;
        for s in &state.snapshots {
            fresh.access.grant(s);
        }
        Self::resume(TestApp, fresh)
    }
    #[expect(clippy::expect_used, reason = "fixture setup")]
    pub fn new_with(app: TestApp, model: TestLibrary) -> Self {
        grant_unique(&model);
        model.state.install(&model).expect("seed catalog");
        Self::resume(app, model)
    }
    #[expect(clippy::expect_used, reason = "fixture snapshot")]
    pub fn resume(app: TestApp, mut model: TestLibrary) -> Self {
        grant_unique(&model);
        let state = std::mem::take(&mut model.state);
        let commits = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = commits.clone();
        let weak = Arc::downgrade(&model.catalog);
        suwop_repository::fixture::on_journal_commit(move |c, family, phase| {
            if std::ptr::eq(c, weak.as_ptr()) {
                let mut snapshot = state.clone();
                read_journals(c, &mut snapshot).expect("read committed journals");
                if family == suwop_repository::journal::JournalFamily::AppleTrash as i64
                    && phase < 0
                {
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
    pub fn commits(&self) -> Vec<CatalogFixture> {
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
                suwop_repository::CommitError::Rejected(suwop_repository::StoreError::Storage),
            )
            .map_err(|e| e.to_string())
    }
    pub fn reject(&self, f: suwop_repository::journal::JournalFamily, n: usize) {
        suwop_repository::fixture::fail_journal(
            &self.catalog,
            f,
            n,
            suwop_repository::CommitError::Rejected(suwop_repository::StoreError::Storage),
        );
    }
    pub fn require_stage<R: suwop_repository::journal::JournalRecord>(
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

pub(super) use super::fixtures::read_journals;

pub(super) fn seeded_test_core(app: TestApp, model: TestLibrary) -> TestCore {
    TestCore::new_with(app, model)
}
pub(super) fn seeded_core(app: TestApp, model: TestLibrary) -> crux_core::Core<TestApp> {
    seeded_test_core(app, model).core
}

fn grant_unique(model: &TestLibrary) {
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
pub(super) fn preview_catalog(state: &CatalogFixture, key: &AssetKey) -> Arc<Catalog> {
    let c = Catalog::open_temp().expect("catalog");
    c.write(|tx| {
        tx.put_kv("apple.scope", &state.apple_scope, None)?;
        for s in &state.snapshots {
            let scope = tx.scope(s.provider, &s.scope)?;
            tx.upsert_assets(scope, &s.assets, suwop_repository::Upsert::Verified)?;
        }
        tx.set_apple_gate(true)?;
        let pk = tx.read().asset_pk(key)?;
        tx.prefer_preview(pk)
    })
    .expect("preview");
    c
}
