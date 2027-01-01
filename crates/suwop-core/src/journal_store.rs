#[cfg(any(test, feature = "test-support"))]
use crate::app::CatalogFixture;
use crate::{domain::StoredAsset, session::SessionAccess};
use std::collections::BTreeMap;
use suwop_repository::{
    Catalog, CommitError, ReadTx, StoreError, journal::JournalRecord, stage::RowRev,
};

pub(crate) fn live_revision(tx: &ReadTx<'_>) -> Result<RowRev, StoreError> {
    tx.live_revision()
}
pub(crate) const ERROR: &str = "操作記録を保存できませんでした。処理を停止しました。";

#[derive(Default)]
pub(crate) struct OperationRows {
    pub external_imports: Vec<crate::external_import::ImportJournal>,
    pub metadata_operations: Vec<crate::metadata::MetadataRecord>,
    pub amazon_uploads: Vec<crate::amazon::UploadRecord>,
    pub apple_visibility_operations: Vec<crate::apple_visibility::AppleVisibilityOperation>,
    pub pending_edit_pastes: Vec<crate::editing::PendingEditPaste>,
    pub pending_uploads: Vec<crate::immich::PendingUpload>,
    pub upload_intents: Vec<crate::immich::UploadIntent>,
    pub pending_trash: Vec<crate::trash::TrashOperation>,
    pub pending_apple_trash: Vec<crate::trash::AppleTrashOperation>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Revisions(BTreeMap<(i64, String), RowRev>);

impl Revisions {
    #[cfg(any(test, feature = "test-support"))]
    pub fn rows<R: JournalRecord>(&mut self, tx: &ReadTx<'_>) -> Result<Vec<R>, StoreError> {
        self.select(tx, |_| true)
    }
    pub(crate) fn related<'a, R: JournalRecord>(
        &mut self,
        tx: &ReadTx<'_>,
        keys: impl IntoIterator<Item = &'a AssetKey>,
    ) -> Result<Vec<R>, StoreError> {
        Ok(tx
            .related::<R>(keys)?
            .into_iter()
            .map(|row| {
                self.record(&row.value, row.rev);
                row.value
            })
            .collect())
    }
    pub(crate) fn select<R: JournalRecord>(
        &mut self,
        tx: &ReadTx<'_>,
        mut include: impl FnMut(&R) -> bool,
    ) -> Result<Vec<R>, StoreError> {
        let mut after = None;
        let mut rows = Vec::new();
        loop {
            let page = tx.journal_page::<R>(after, 512)?;
            let more = page.len() == 512;
            for (ordinal, row) in page {
                after = Some(ordinal);
                if !include(&row.value) {
                    continue;
                }
                self.record(&row.value, row.rev);
                rows.push(row.value);
            }
            if !more {
                return Ok(rows);
            }
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn project(&mut self, c: &Catalog, s: &mut CatalogFixture) -> Result<(), StoreError> {
        c.read(|tx| {
            s.external_imports.clear();
            s.metadata_operations.clear();
            s.immich_live_operations = self.rows(tx)?;
            s.immich_live_unstarted_closures = self.rows(tx)?;
            s.amazon_uploads.clear();
            s.immich_visibility_operations = self.rows(tx)?;
            s.protected_entries = self.rows(tx)?;
            s.apple_visibility_operations = self.rows(tx)?;
            s.pending_edit_pastes = self.rows(tx)?;
            s.pending_trash = self.rows(tx)?;
            s.pending_apple_trash = self.rows(tx)?;
            s.pending_uploads.clear();
            s.upload_intents.clear();
            Ok(())
        })
    }
    #[cfg(any(test, feature = "test-support"))]
    fn uploads(&mut self, c: &Catalog, s: &mut CatalogFixture) -> Result<(), StoreError> {
        c.read(|tx| {
            s.pending_uploads = self.rows(tx)?;
            s.upload_intents = self.rows(tx)?;
            s.amazon_uploads = self.rows(tx)?;
            Ok(())
        })
    }
    fn one<R: JournalRecord>(&mut self, tx: &ReadTx<'_>, id: &str) -> Result<Vec<R>, StoreError> {
        let Some(row) = tx.journal::<R>(id)? else {
            return Ok(Vec::new());
        };
        self.record(&row.value, row.rev);
        Ok(vec![row.value])
    }
    pub fn load_event(
        &mut self,
        c: &Catalog,
        s: &mut OperationRows,
        event: &crate::app::Event,
    ) -> Result<(), StoreError> {
        use crate::{app::Event, external_import::ImportJournal, metadata::MetadataRecord};
        if matches!(event, Event::Initialize { .. }) {
            return Ok(());
        }
        match event {
            Event::Copy { keys, id, .. }
            | Event::CopyTo { keys, id, .. }
            | Event::InspectOriginals { keys, id, .. }
            | Event::RepairRawStack { keys, id, .. }
            | Event::DiagnoseAppleRaw { keys, id, .. }
            | Event::VerifyOriginals { keys, id, .. }
            | Event::CopyOriginals { keys, id, .. }
            | Event::CopyNext { keys, id, .. }
            | Event::CopyToConnection { keys, id, .. } => c.read(|tx| {
                s.pending_uploads = self.select(tx, |r: &crate::immich::PendingUpload| {
                    keys.contains(&r.source.key)
                })?;
                s.upload_intents = self.select(tx, |r: &crate::immich::UploadIntent| {
                    keys.contains(&r.source.key)
                })?;
                let mut scopes = BTreeSet::new();
                s.amazon_uploads = self.select(tx, |r: &crate::amazon::UploadRecord| {
                    r.receipt_id == *id
                        || (r.phase() != crate::amazon::UploadRecordPhase::Verified
                            && scopes.insert(r.scope.clone()))
                })?;
                Ok(())
            })?,
            Event::ForgetUploadRecord { key } => {
                s.pending_uploads = c.read(|tx| self.one(tx, &serde_json::to_string(key)?))?;
            }
            Event::ForgetUploadIntent { token, .. } => {
                s.upload_intents = c.read(|tx| self.one(tx, token))?;
            }
            Event::ResolveEditPaste { key, .. } => {
                s.pending_edit_pastes = c.read(|tx| self.one(tx, &serde_json::to_string(key)?))?;
            }
            Event::TrashBoth { id, .. } => {
                s.pending_trash = c.read(|tx| self.one(tx, id))?;
                s.pending_apple_trash = c.read(|tx| self.one(tx, id))?;
            }
            Event::ChangeTrash { id, .. } | Event::ResolveTrash { id } => {
                s.pending_trash = c.read(|tx| self.one(tx, id))?;
            }
            Event::TrashApple { id, .. } | Event::ResolveAppleTrash { id } => {
                s.pending_apple_trash = c.read(|tx| self.one(tx, id))?;
            }
            Event::UnhideApple { record_id, .. } | Event::InspectAppleVisibility { record_id } => {
                s.apple_visibility_operations = c.read(|tx| {
                    use crate::apple_visibility::AppleVisibilityOperation;
                    let Some(row) = tx.journal::<AppleVisibilityOperation>(record_id)? else {
                        return Ok(vec![]);
                    };
                    self.related(tx, row.value.targets.iter().map(|t| &t.key))
                })?;
            }
            Event::ImportStaged { id, .. }
            | Event::Duplicate { id, .. }
            | Event::InspectImport { id } => {
                s.external_imports = c.read(|tx| {
                    let target = if matches!(event, Event::InspectImport { .. }) {
                        tx.journal::<ImportJournal>(id)?
                            .ok_or(StoreError::Invalid)?
                            .value
                            .staging_operation
                    } else {
                        id.clone()
                    };
                    self.select(tx, |r: &ImportJournal| r.staging_operation == target)
                })?;
            }
            Event::EditMetadata { .. }
            | Event::InspectMetadata { .. }
            | Event::RestoreMetadata { .. } => {
                s.metadata_operations = c.read(|tx| {
                    let keys = match event {
                        Event::EditMetadata { keys, .. } => keys.clone(),
                        Event::InspectMetadata { operation_id }
                        | Event::RestoreMetadata { operation_id, .. } => {
                            tx.journal::<MetadataRecord>(operation_id)?
                                .ok_or(StoreError::Invalid)?
                                .value
                                .keys
                        }
                        _ => return Err(StoreError::Invalid),
                    };
                    self.related(tx, &keys)
                })?;
            }
            _ => {}
        }
        Ok(())
    }
    pub fn get<R: JournalRecord>(&self, r: &R) -> Option<RowRev> {
        self.0
            .get(&(R::FAMILY as i64, r.id().into_owned()))
            .copied()
    }
    pub fn record<R: JournalRecord>(&mut self, r: &R, rev: RowRev) {
        self.0.insert((R::FAMILY as i64, r.id().into_owned()), rev);
    }
    pub fn batch<R: JournalRecord>(
        &mut self,
        c: &Catalog,
        changes: &[suwop_repository::stage::JournalChange<'_, R>],
    ) -> Result<(), CommitError> {
        use suwop_repository::stage::JournalChange;
        if changes.is_empty() {
            return Ok(());
        }
        let stages = c.persist_batch(changes)?;
        for (change, stage) in changes.iter().zip(stages) {
            let rev = stage.revision();
            match *change {
                JournalChange::Stage(r, _) => {
                    stage.authorize(r)?;
                    self.record(r, rev);
                }
                JournalChange::Result(r, _) => self.record(r, rev),
                JournalChange::Remove(r, _) => {
                    self.0.remove(&(R::FAMILY as i64, r.id().into_owned()));
                }
            }
        }
        Ok(())
    }
    pub fn save<R: JournalRecord>(
        &mut self,
        c: &Catalog,
        r: &R,
        native: bool,
        assets: &[StoredAsset],
    ) -> Result<(), CommitError> {
        let expected = self.get(r);
        let rev = if native {
            let stage = c.persist_stage(r, expected)?;
            let rev = stage.revision();
            stage.authorize(r)?;
            rev
        } else if assets.is_empty() {
            c.persist_result(r, expected)?
        } else {
            c.persist_result_with_assets(r, expected, assets)?
        };
        self.record(r, rev);
        Ok(())
    }
    pub fn save_with<R: JournalRecord>(
        &mut self,
        c: &Catalog,
        r: &R,
        assets: &[StoredAsset],
        apply: impl FnOnce(&mut suwop_repository::WriteTx<'_>) -> Result<(), StoreError>,
    ) -> Result<(), CommitError> {
        let rev = c.persist_result_with(r, self.get(r), assets, apply)?;
        self.record(r, rev);
        Ok(())
    }
    pub fn remove<R: JournalRecord>(
        &mut self,
        c: &Catalog,
        r: &R,
        assets: &[StoredAsset],
    ) -> Result<(), CommitError> {
        let rev = self.get(r).ok_or(StoreError::Stale)?;
        if assets.is_empty() {
            c.persist_removal::<R>(&r.id(), rev)?;
        } else {
            c.persist_removal_with_assets::<R>(&r.id(), rev, assets)?;
        }
        self.0.remove(&(R::FAMILY as i64, r.id().into_owned()));
        Ok(())
    }
    pub fn promote(
        &mut self,
        c: &Catalog,
        i: &crate::immich::UploadIntent,
        p: &crate::immich::PendingUpload,
    ) -> Result<(), CommitError> {
        let rev = c.persist_promotion(i, self.get(i).ok_or(StoreError::Stale)?, p)?;
        self.record(p, rev);
        self.0.remove(&(
            crate::immich::UploadIntent::FAMILY as i64,
            i.id().into_owned(),
        ));
        Ok(())
    }
}
pub(crate) fn failure(a: &SessionAccess, e: CommitError) -> String {
    if matches!(e, CommitError::Unknown(_)) {
        a.mark_uncertain();
    }
    ERROR.into()
}
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn published(model: &crate::app::TestLibrary) -> CatalogFixture {
    if !model.state.snapshots.is_empty()
        || !model.state.albums.is_empty()
        || !model.state.receipts.is_empty()
        || !model.state.apple_visibility_operations.is_empty()
        || !model.state.pending_uploads.is_empty()
    {
        return crate::protection::ordinary_state_view(model).into_owned();
    }
    let mut records = crate::session::inspect(&model.catalog, &model.access).unwrap_or_default();
    let roster = model.roster();
    records.amazon_connection = roster.amazon_connection;
    records.amazon_connections = roster.amazon_connections;
    let mut ordinary = crate::protection::overlay(model, &records);
    let mut rows = Revisions::default();
    let mut pending = CatalogFixture::default();
    if rows.uploads(&model.catalog, &mut pending).is_err() {
        model.access.mark_uncertain();
    }
    if !pending.amazon_uploads.is_empty()
        || !pending.upload_intents.is_empty()
        || !pending.pending_uploads.is_empty()
    {
        let s = ordinary.to_mut();
        s.amazon_uploads = pending.amazon_uploads;
        s.pending_uploads = pending.pending_uploads;
        s.upload_intents = pending.upload_intents;
    }
    ordinary.into_owned()
}
use crate::domain::AssetKey;
use std::{collections::BTreeSet, sync::Arc};
use suwop_repository::fences::FenceKind;
#[derive(Debug, Default)]
pub struct SessionFences(Option<(Arc<Catalog>, FenceKind, SessionAccess)>);
impl SessionFences {
    pub(crate) fn new(c: &Arc<Catalog>, kind: FenceKind, a: &SessionAccess) -> Self {
        Self(Some((c.clone(), kind, a.clone())))
    }
    pub fn keys(&self) -> BTreeSet<AssetKey> {
        let Some((c, k, a)) = &self.0 else {
            return BTreeSet::new();
        };
        c.read(|tx| tx.session_keys(*k)).unwrap_or_else(|_| {
            a.mark_uncertain();
            BTreeSet::new()
        })
    }
    pub fn contains(&self, key: &AssetKey) -> bool {
        self.0
            .as_ref()
            .is_some_and(|(c, k, _)| c.read(|tx| tx.session_held(*k, key)).unwrap_or(true))
    }
    pub fn is_empty(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|(c, k, _)| matches!(c.read(|tx| tx.has_session_fences(*k)), Ok(false)))
    }
    fn change(
        &self,
        update: impl FnOnce(&mut suwop_repository::WriteTx<'_>, FenceKind) -> Result<(), StoreError>,
    ) -> bool {
        let Some((c, k, a)) = &self.0 else {
            return false;
        };
        if c.write(|tx| update(tx, *k)).is_err() {
            a.mark_uncertain();
            return false;
        }
        true
    }
    pub fn extend(&self, keys: impl IntoIterator<Item = AssetKey>) -> bool {
        self.change(|tx, k| {
            for key in keys {
                tx.session_key(k, &key, true)?;
            }
            Ok(())
        })
    }
    pub fn insert(&self, key: AssetKey) -> bool {
        self.extend([key])
    }
    pub fn remove(&self, key: &AssetKey) {
        self.change(|tx, k| tx.session_key(k, key, false));
    }
    pub fn clear(&self) {
        self.change(|tx, k| tx.clear_fences("session", k));
    }
}

macro_rules! history {
    ($fn:ident,$kind:ident,$ty:ty) => {
        pub(crate) fn $fn(model: &crate::app::Model) -> Vec<$ty> {
            use crate::query::{HistoryFamily, HistoryRecord, JournalPage};
            let session = crate::session::SessionSnapshot::from_model(model);
            model
                .catalog
                .read(|tx| {
                    let page = JournalPage {
                        family: HistoryFamily::$kind,
                        limit: 100,
                        after: None,
                    };
                    Ok(page
                        .read(tx, &session, 0)?
                        .into_iter()
                        .rev()
                        .filter_map(|entry| match entry.record {
                            HistoryRecord::$kind(row) => Some(*row),
                            _ => None,
                        })
                        .collect())
                })
                .unwrap_or_default()
        }
    };
}
history!(imports, Import, crate::external_import::ImportJournal);
#[cfg(any(test, feature = "test-support"))]
history!(metadata, Metadata, crate::metadata::MetadataRecord);
