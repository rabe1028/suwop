use crate::{
    app::SavedLibrary,
    immich_live_writes::{Batch, UnstartedClosure},
    journal_store::Revisions,
};
use std::sync::{Arc, Mutex};
use suwop_catalog::{Catalog, CommitError, StoreError, journal::JournalRecord};
#[derive(Debug, Clone)]
pub(super) struct SaveFailure {
    pub(super) state: Option<Box<SavedLibrary>>,
    pub(super) uncertain: bool,
}
#[derive(Debug, Clone)]
pub(super) struct Journal {
    catalog: Arc<Catalog>,
    revision: Arc<Mutex<suwop_catalog::stage::RowRev>>,
}
impl Journal {
    pub(super) fn open(catalog: Arc<Catalog>) -> Result<Self, StoreError> {
        let revision = catalog.read(|tx| Ok(Arc::new(Mutex::new(tx.live_revision()?))))?;
        Ok(Self { catalog, revision })
    }
    #[cfg(test)]
    fn read(&self) -> Result<SavedLibrary, StoreError> {
        self.catalog.read(|tx| {
            if tx.live_revision()? != *self.revision.lock().map_err(|_| StoreError::Storage)? {
                return Err(StoreError::Stale);
            }
            Ok(SavedLibrary {
                immich_live_operations: Revisions::default().rows(tx)?,
                ..SavedLibrary::default()
            })
        })
    }
    pub(super) fn read_batch(&self, id: &str) -> Result<SavedLibrary, StoreError> {
        let batch = self
            .catalog
            .read(|tx| tx.journal::<Batch>(id))?
            .ok_or(StoreError::Invalid)?;
        self.for_resources(&batch.value.intent.resources)
    }
    pub(super) fn for_resources(
        &self,
        resources: &[super::super::Resource],
    ) -> Result<SavedLibrary, StoreError> {
        let expected = self.revision.lock().map_err(|_| StoreError::Storage)?;
        self.catalog.read(|tx| {
            if tx.live_revision()? != *expected {
                return Err(StoreError::Stale);
            }
            let mut rev = Revisions::default();
            let keys = resources
                .iter()
                .map(|r| &r.initial.key)
                .collect::<std::collections::BTreeSet<_>>();
            let protected_entries = rev
                .select(tx, |p: &crate::protection::PersistentProtectedEntry| {
                    keys.contains(&p.key)
                })?;
            let immich_visibility_operations = rev.select(
                tx,
                |p: &crate::immich_visibility::ImmichVisibilityOperation| keys.contains(&p.key),
            )?;
            let mut batches = rev.select(tx, |batch: &Batch| {
                batch
                    .intent
                    .resources
                    .iter()
                    .any(|r| keys.contains(&r.initial.key))
            })?;
            let mut ids = batches
                .iter()
                .map(|b| b.id.clone())
                .collect::<std::collections::BTreeSet<_>>();
            let closures = rev.select(tx, |row: &UnstartedClosure| {
                row.references.iter().any(|r| ids.contains(&r.batch_id))
            })?;
            let mut missing = closures
                .iter()
                .flat_map(|c| &c.references)
                .chain(batches.iter().flat_map(|b| &b.intent.supersedes))
                .map(|r| r.batch_id.clone())
                .collect::<Vec<_>>();
            while let Some(id) = missing.pop() {
                if ids.insert(id.clone()) {
                    let target = tx.journal::<Batch>(&id)?.ok_or(StoreError::Invalid)?.value;
                    missing.extend(target.intent.supersedes.iter().map(|r| r.batch_id.clone()));
                    batches.push(target);
                }
            }
            Ok(SavedLibrary {
                protected_entries,
                immich_visibility_operations,
                schema_version: super::super::CURRENT_SCHEMA_VERSION,
                immich_live_operations: batches,
                immich_live_unstarted_closures: closures,
                ..SavedLibrary::default()
            })
        })
    }
    pub(super) fn save(
        &self,
        before: &SavedLibrary,
        desired: &SavedLibrary,
    ) -> Result<SavedLibrary, SaveFailure> {
        self.commit(before, desired).map_err(|e| SaveFailure {
            state: None,
            uncertain: matches!(
                e,
                CommitError::Unknown(_) | CommitError::Rejected(StoreError::Stale)
            ),
        })?;
        Ok(desired.clone())
    }
    fn commit(&self, before: &SavedLibrary, desired: &SavedLibrary) -> Result<(), CommitError> {
        let mut expected = self.revision.lock().map_err(|_| StoreError::Storage)?;
        let mut revisions = Revisions::default();
        for batch in &desired.immich_live_operations {
            let old = before
                .immich_live_operations
                .iter()
                .find(|r| r.id == batch.id);
            if old != Some(batch) {
                self.catalog.read(|tx| {
                    if tx.live_revision()? != *expected {
                        return Err(StoreError::Stale);
                    }
                    if let Some(row) = tx.journal::<Batch>(&batch.id)? {
                        if old != Some(&row.value) {
                            return Err(StoreError::Stale);
                        }
                        revisions.record(batch, row.rev);
                    } else if old.is_some() {
                        return Err(StoreError::Stale);
                    }
                    Ok(())
                })?;
                revisions.save(&self.catalog, batch, batch.starts_attempt(old), &[])?;
                *expected += 1;
            }
        }
        for row in &desired.immich_live_unstarted_closures {
            if !before.immich_live_unstarted_closures.contains(row) {
                if self
                    .catalog
                    .read(|tx| Ok(tx.live_revision()? != *expected))?
                {
                    return Err(StoreError::Stale.into());
                }
                revisions.save(&self.catalog, row, false, &[])?;
                *expected += 1;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
