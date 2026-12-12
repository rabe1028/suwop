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
    pub(super) fn read(&self) -> Result<SavedLibrary, StoreError> {
        let expected = self.revision.lock().map_err(|_| StoreError::Storage)?;
        self.catalog.read(|tx| {
            if tx.live_revision()? != *expected {
                return Err(StoreError::Stale);
            }
            let mut rev = Revisions::default();
            let protected_entries = rev.rows(tx)?;
            let immich_visibility_operations = rev.rows(tx)?;
            let batches = rev.rows::<Batch>(tx)?;
            let closures = rev.rows::<UnstartedClosure>(tx)?;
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
