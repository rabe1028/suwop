#[cfg(any(test, feature = "test-support"))]
use crate::app::CatalogFixture;
use crate::{
    domain::{Provider, ScanAccess},
    immich::Version,
};
use std::sync::Arc;
#[derive(Debug, Default)]
pub struct SessionSnapshot {
    pub current: u64,
    pub verified_trash: Option<String>,
    pub full: u64,
    pub apple_ok: bool,
    pub immich: Option<(String, Version)>,
    pub roster: Arc<Roster>,
    pub albums: Arc<Roster>,
    pub busy: bool,
    pub ready: bool,
    pub generations: [u64; 5],
    pub gate: WriteGateFlags,
}
#[derive(Debug, Default)]
pub struct WriteGateFlags {
    pub library_blocked: bool,
    pub visibility: Option<crate::immich_visibility::ImmichVisibilityWriteAvailability>,
    pub live_available: bool,
    pub archive_available: bool,
}
impl SessionSnapshot {
    #[must_use]
    pub fn from_model(model: &crate::app::Model) -> Self {
        use std::sync::atomic::Ordering::SeqCst;
        let roster = model.access.roster();
        let apple_ok = model.ready
            && roster.iter().any(|(provider, _, access)| {
                *provider == Provider::Apple && *access != ScanAccess::Unavailable
            });
        Self {
            apple_ok,
            verified_trash: model.access.verified_trash(),
            roster,
            albums: model.access.albums(),
            immich: model
                .session
                .as_ref()
                .map(|s| (s.scope.clone(), s.version.clone())),
            busy: model.busy,
            ready: model.ready,
            gate: WriteGateFlags {
                visibility: crate::immich_visibility::write_availability(model),
                live_available: crate::immich_live_writes::runtime::prepare_state_available(model)
                    && !model
                        .write_gate()
                        .blocks(crate::app::Gate::LockedMembership),
                archive_available: model.ready
                    && !model.write_gate().blocks(crate::app::Gate::ArchiveMutation),
                library_blocked: model.write_gate().blocks(crate::app::Gate::LibraryWorkflow),
            },
            generations: [
                model.ordinary_generation.load(SeqCst),
                model.apple_generation.load(SeqCst),
                model.protection.generation.load(SeqCst),
                model.immich_locked.generation.load(SeqCst),
                model.immich_durable.archive.generation(),
            ],
            ..Default::default()
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "Only infallible standalone and Default constructors use this. FFI opens fallibly."
)]
pub(crate) fn temporary_catalog() -> Arc<suwop_repository::Catalog> {
    suwop_repository::Catalog::open_temp().expect("temporary catalog unavailable")
}

type Roster = Vec<(Provider, String, ScanAccess)>;

#[derive(Debug, Clone, Default)]
pub struct SessionAccess(
    Arc<std::sync::Mutex<Arc<Roster>>>,
    Arc<std::sync::atomic::AtomicBool>,
    Arc<std::sync::Mutex<Option<String>>>,
    Arc<std::sync::Mutex<Option<crate::workflow::roster::Roster>>>,
    Arc<std::sync::Mutex<Arc<Roster>>>,
    Arc<std::sync::Mutex<AppleCheck>>,
);

#[derive(Debug, Default)]
enum AppleCheck {
    #[default]
    Idle,
    Checking,
    Pending(f64),
}

fn grant_scope(
    roster: &std::sync::Mutex<Arc<Roster>>,
    provider: Provider,
    scope: &str,
    access: ScanAccess,
) {
    if let Ok(mut roster) = roster.lock() {
        let rows = Arc::make_mut(&mut roster);
        rows.retain(|(p, name, _)| *p != provider || name != scope);
        rows.push((provider, scope.to_owned(), access));
    }
}

impl SessionAccess {
    fn apple_check(&self) -> std::sync::MutexGuard<'_, AppleCheck> {
        self.5
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// Both nested refreshes and observer commands claim the same cursor
    /// before issuing IO. Hold the mutex only for the state transition.
    pub(crate) fn start_apple_check(&self, notice: Option<f64>) -> bool {
        let mut state = self.apple_check();
        if matches!(*state, AppleCheck::Idle) {
            *state = AppleCheck::Checking;
            return true;
        }
        if let Some(now) = notice {
            *state = AppleCheck::Pending(now);
        }
        false
    }
    pub(crate) fn apple_idle(&self) -> bool {
        matches!(*self.apple_check(), AppleCheck::Idle)
    }
    pub(crate) fn finish_apple_check(&self) -> Option<f64> {
        match std::mem::take(&mut *self.apple_check()) {
            AppleCheck::Pending(now) => Some(now),
            AppleCheck::Checking | AppleCheck::Idle => None,
        }
    }
    pub(crate) fn retire_apple_notices(&self) {
        let mut state = self.apple_check();
        if matches!(*state, AppleCheck::Pending(_)) {
            *state = AppleCheck::Checking;
        }
    }

    pub(crate) fn acknowledge(&self, roster: &crate::workflow::roster::Roster) {
        if let Ok(mut cache) = self.3.lock() {
            *cache = Some(roster.clone());
        }
    }
    pub(crate) fn verified_trash(&self) -> Option<String> {
        self.2.lock().ok()?.clone()
    }
    pub fn set_verified_trash(&self, scope: Option<String>) {
        if let Ok(mut current) = self.2.lock() {
            *current = scope;
        }
    }
    pub(crate) fn mark_uncertain(&self) {
        self.1.store(true, std::sync::atomic::Ordering::Release);
    }
    pub(crate) fn uncertain(&self) -> bool {
        self.1.load(std::sync::atomic::Ordering::Acquire)
    }
    fn roster(&self) -> Arc<Roster> {
        self.0.lock().map_or_default(|v| v.clone())
    }

    pub fn grant(&self, snapshot: &crate::domain::LibrarySnapshot) {
        grant_scope(&self.0, snapshot.provider, &snapshot.scope, snapshot.access);
    }

    fn albums(&self) -> Arc<Roster> {
        self.4.lock().map_or_default(|v| v.clone())
    }

    #[cfg(any(test, feature = "test-support"))]
    fn album_access(&self, provider: Provider, scope: &str, stored: ScanAccess) -> ScanAccess {
        if self
            .albums()
            .iter()
            .any(|(p, name, level)| *p == provider && name == scope && *level == stored)
        {
            stored
        } else {
            ScanAccess::Unavailable
        }
    }

    pub(crate) fn grant_albums(&self, snapshot: &crate::albums::AlbumSnapshot) {
        grant_scope(&self.4, snapshot.provider, &snapshot.scope, snapshot.access);
    }

    pub(crate) fn revoke_albums(&self, provider: Option<Provider>, scope: Option<&str>) {
        if let Ok(mut roster) = self.4.lock() {
            Arc::make_mut(&mut roster).retain(|(p, name, _)| {
                provider.is_some_and(|v| v != *p) || scope.is_some_and(|s| s != name)
            });
        }
    }

    pub(crate) fn revoke(
        &self,
        catalog: &suwop_repository::Catalog,
        provider: Option<Provider>,
    ) -> Result<(), String> {
        if provider.is_none() {
            self.revoke_albums(None, None);
        }
        if provider.is_none_or(|p| p == Provider::Immich) {
            self.set_verified_trash(None);
        }
        let mut roster = self.0.lock().map_err(|_| STORAGE_ERROR)?;
        let old = roster.clone();
        Arc::make_mut(&mut roster).retain(|(p, _, _)| provider.is_some_and(|v| v != *p));
        if old.len() == roster.len() {
            return Ok(());
        }
        catalog
            .write(|tx| {
                for (p, name, _) in old
                    .iter()
                    .filter(|(p, _, _)| provider.is_none_or(|v| v == *p))
                {
                    let scope = tx.scope(*p, name)?;
                    tx.set_full_access(scope, false)?;
                    if *p == Provider::Apple {
                        tx.set_apple_gate(false)?;
                    }
                }
                Ok(())
            })
            .map_err(|_| STORAGE_ERROR)?;
        Ok(())
    }
}
pub(crate) const STORAGE_ERROR: &str = "写真の一覧を保存できませんでした。";

use crate::{app::Model, domain::AssetKey, immich_visibility::ImmichVisibilityOperation};
use suwop_repository::{fences::FenceKind, journal::JournalRecord};

impl SessionAccess {
    pub(crate) fn registered(&self, provider: Provider, scope: &str) -> bool {
        self.roster()
            .iter()
            .any(|(p, s, _)| *p == provider && s == scope)
    }
    pub(crate) fn invalidate_scope(&self, provider: Provider, scope: &str) {
        if let Ok(mut roster) = self.0.lock() {
            for (p, s, a) in Arc::make_mut(&mut roster) {
                if *p == provider && s == scope {
                    *a = ScanAccess::Unavailable;
                }
            }
        }
    }
    pub(crate) fn access(&self, provider: Provider, scope: &str) -> ScanAccess {
        self.roster()
            .iter()
            .find(|(p, s, _)| *p == provider && s == scope)
            .map_or(ScanAccess::Unavailable, |r| r.2)
    }
}

impl Model {
    pub(crate) fn roster(&self) -> crate::workflow::roster::Roster {
        if self.access.uncertain()
            && let Ok(cache) = self.access.3.lock()
            && let Some(previous) = cache.as_ref()
        {
            return previous.clone();
        }
        self.catalog
            .read(crate::workflow::roster::Roster::read)
            .unwrap_or_else(|_| {
                self.access.mark_uncertain();
                crate::workflow::roster::Roster::default()
            })
    }
    pub(crate) fn fenced(&self, key: &AssetKey, kinds: &[FenceKind]) -> bool {
        self.catalog
            .read(|tx| {
                Ok(tx
                    .fences(std::slice::from_ref(key))?
                    .iter()
                    .any(|(_, kind)| kinds.contains(kind)))
            })
            .unwrap_or(true)
    }
    pub(crate) fn protected(&self, key: &AssetKey) -> bool {
        self.fenced(key, &[FenceKind::AppProtected])
    }
    pub(crate) fn record<R: JournalRecord>(&self, id: &str) -> Option<R> {
        self.catalog
            .read(|tx| tx.journal::<R>(id))
            .ok()
            .flatten()
            .map(|r| r.value)
    }
    pub(crate) fn private_page<R: JournalRecord>(
        &self,
        after: Option<i64>,
        include: impl Fn(&R) -> bool,
    ) -> (Vec<R>, Option<i64>) {
        let mut cursor = after;
        let mut rows = Vec::new();
        loop {
            let Ok(page) = self.catalog.read(|tx| tx.history::<R>(cursor, 25)) else {
                return (vec![], None);
            };
            let end = page.len() < 25;
            for (ordinal, row) in page {
                if include(&row) {
                    if rows.len() == 25 {
                        rows.reverse();
                        return (rows, cursor);
                    }
                    rows.push(row);
                }
                cursor = Some(ordinal);
            }
            if end {
                rows.reverse();
                return (rows, None);
            }
        }
    }
    pub(crate) fn recent<R: JournalRecord>(&self) -> Vec<R> {
        self.catalog
            .read(|tx| {
                Ok(tx
                    .history::<R>(None, 100)?
                    .into_iter()
                    .rev()
                    .map(|(_, r)| r)
                    .collect())
            })
            .unwrap_or_default()
    }
    pub(crate) fn visibility(&self, key: &AssetKey) -> Vec<ImmichVisibilityOperation> {
        self.catalog
            .read(|tx| {
                crate::journal_store::Revisions::default()
                    .select(tx, |r: &ImmichVisibilityOperation| r.key == *key)
            })
            .unwrap_or_else(|_| {
                self.access.mark_uncertain();
                Vec::new()
            })
    }
}

#[cfg(test)]
pub(crate) fn seed(
    catalog: &suwop_repository::Catalog,
    access: &SessionAccess,
    state: &CatalogFixture,
) {
    let mut roster = crate::workflow::roster::Roster::from(state);
    if let Some(settings) = &state.connection
        && !roster
            .immich_connections
            .iter()
            .any(|c| c.settings.credential_id == settings.credential_id)
    {
        roster.immich_connections = vec![crate::connections::ImmichConnection {
            scope: "scope".into(),
            settings: settings.clone(),
            version: Version {
                major: 3,
                minor: 2,
                patch: 4,
            },
        }];
    }
    if let Some(active) = &state.amazon_connection {
        roster.amazon_connections = vec![active.clone()];
    }
    for s in &state.snapshots {
        access.grant(s);
    }
    assert!(
        catalog
            .write(|tx| {
                tx.put_connections(&roster)?;
                for s in &state.snapshots {
                    let scope = tx.scope(s.provider, &s.scope)?;
                    tx.upsert_assets(scope, &s.assets, suwop_repository::Upsert::Verified)?;
                    if s.provider == Provider::Apple {
                        tx.set_apple_gate(true)?;
                    }
                }
                for r in &state.immich_live_operations {
                    tx.fixture_journal(r)?;
                }
                for r in &state.immich_visibility_operations {
                    tx.fixture_journal(r)?;
                }
                Ok(())
            })
            .is_ok()
    );
}

#[derive(Debug)]
pub(crate) struct SessionMap<T>(suwop_repository::session::Rows, std::marker::PhantomData<T>);
impl<T> Default for SessionMap<T> {
    fn default() -> Self {
        Self(
            suwop_repository::session::Rows::default(),
            std::marker::PhantomData,
        )
    }
}
impl<T: serde::Serialize + serde::de::DeserializeOwned> SessionMap<T> {
    pub(crate) fn get(&self, key: &AssetKey) -> Option<T> {
        self.0.get(&serde_json::to_string(key).ok()?).ok().flatten()
    }
    pub(crate) fn insert(&mut self, key: &AssetKey, value: &T) {
        if serde_json::to_string(&key).map_or(true, |id| self.0.put(&id, value).is_err()) {
            self.clear();
        }
    }
    pub(crate) fn remove(&mut self, key: &AssetKey) {
        if serde_json::to_string(key).map_or(true, |id| self.0.remove(&id).is_err()) {
            self.clear();
        }
    }
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(crate) fn page(&self, after: i64) -> Result<Vec<(i64, T)>, suwop_repository::StoreError> {
        self.0.page(after)
    }
    pub(crate) fn values(&self) -> impl Iterator<Item = T> {
        let mut after = 0;
        std::iter::from_fn(move || {
            let page = self.0.page::<T>(after).ok()?;
            after = page.last()?.0;
            Some(page.into_iter().map(|(_, v)| v))
        })
        .flatten()
    }
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn inspect(
    catalog: &suwop_repository::Catalog,
    access: &SessionAccess,
) -> Result<CatalogFixture, suwop_repository::StoreError> {
    use crate::albums::{AlbumKey, AlbumSnapshot, StoredAlbum};
    let mut state = catalog.read(|tx| {
        let mut s = tx.connections::<CatalogFixture>()?;
        s.apple_scope = tx.kv::<String>("apple.scope")?.map_or_default(|r| r.value);
        s.schema_version = crate::immich_live_writes::CURRENT_SCHEMA_VERSION;
        s.edit_clipboard = tx.kv("edit.clipboard")?.map(|r| r.value);
        s.receipts = tx.recent_receipts(None, 512)?;
        s.receipts.reverse();
        let albums = tx.albums_page(
            true,
            suwop_repository::browse::AlbumAccess::CANONICAL,
            (-1, -1),
            512,
            None,
            None,
        )?;
        let mut headers = tx.scope_headers()?;
        headers.sort_by_key(|h| tx.album_scope_id(h.provider, &h.name).ok().map(|id| id.0));
        for header in headers {
            let provider = header.provider;
            let scope = header.name;
            let id = tx.album_scope_id(provider, &scope)?;
            let assets = tx.fixture_assets(id)?;
            if !assets.is_empty()
                || header.date.is_some()
                || access.registered(provider, &scope)
                || (provider == Provider::Immich
                    && s.immich_connections.iter().any(|a| a.scope == scope))
                || (provider == Provider::Amazon
                    && s.amazon_connections.iter().any(|a| a.scope == scope))
            {
                s.snapshots.push(crate::domain::LibrarySnapshot {
                    provider,
                    scope: scope.clone(),
                    access: access.access(provider, &scope),
                    scanned_at: header.date,
                    assets,
                });
            }
            if let Ok((a, collections)) = tx.album_scope(id) {
                let mut rows = vec![];
                for row in albums
                    .iter()
                    .filter(|r| r.provider == provider && r.name == scope)
                {
                    rows.push(StoredAlbum {
                        key: AlbumKey {
                            provider,
                            scope: scope.clone(),
                            album_id: row.native.clone(),
                        },
                        title: row.title.clone(),
                        permissions: serde_json::from_str(&row.permissions)?,
                        members: tx
                            .members(row.id, 0)?
                            .into_iter()
                            .map(|asset_id| AssetKey {
                                provider,
                                scope: scope.clone(),
                                asset_id,
                            })
                            .collect(),
                    });
                }
                s.albums.push(AlbumSnapshot {
                    provider,
                    scope: scope.clone(),
                    access: access.album_access(provider, &scope, a),
                    collections,
                    albums: rows,
                });
            }
            if provider == Provider::Immich {
                let items = tx.trash_page(id, 0)?;
                let verified = access.verified_trash().as_ref() == Some(&scope);
                if !items.is_empty()
                    || verified
                    || tx
                        .kv::<String>("fixture.trash")?
                        .is_some_and(|row| row.value == scope)
                {
                    s.trash = Some(crate::trash::TrashSnapshot {
                        scope,
                        items,
                        verified,
                    });
                }
            }
        }
        Ok(s)
    })?;
    crate::journal_store::Revisions::default().project(catalog, &mut state)?;
    Ok(state)
}

#[cfg(all(test, feature = "test-support"))]
#[test]
fn private_history_pages_keep_authorized_rows_beyond_the_first_hundred()
-> Result<(), Box<dyn std::error::Error>> {
    let model = Model::default();
    let mut row = crate::synthetic::generate(246, 200)
        .immich_visibility_operations
        .remove(0);
    model.catalog.write(|tx| {
        for i in 0..150 {
            row.id = format!("record-{i}");
            row.scope = if i % 2 == 0 { "mine" } else { "other" }.to_owned();
            tx.fixture_journal(&row)?;
        }
        Ok(())
    })?;
    let mut after = None;
    for first in [100, 50, 0] {
        let (page, next) =
            model.private_page::<ImmichVisibilityOperation>(after, |r| r.scope == "mine");
        assert_eq!(page.len(), 25);
        assert_eq!(page[0].id, format!("record-{first}"));
        assert!(page.iter().all(|r| r.scope == "mine"));
        assert_eq!(next.is_some(), first != 0);
        after = next;
    }
    Ok(())
}
