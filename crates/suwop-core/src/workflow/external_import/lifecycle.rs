//! Terminate only work which durable storage proves was never submitted.
use super::{ImportJournal, ImportPhase, Runtime, ShellOperation, io};

impl Runtime<'_> {
    pub(in crate::workflow) async fn recover_imports(&mut self) -> Result<(), String> {
        let operations = suwop_repository::session::Rows::default();
        self.catalog
            .read(|tx| {
                let mut after = None;
                loop {
                    let page = tx.journal_page::<ImportJournal>(after, 128)?;
                    if page.is_empty() {
                        return Ok(());
                    }
                    for (id, row) in page {
                        after = Some(id);
                        let op = row.value.staging_operation;
                        operations.put(&op, &op)?;
                    }
                }
            })
            .map_err(|_| crate::journal_store::ERROR)?;
        let mut cursor = 0;
        loop {
            let page = operations
                .page::<String>(cursor)
                .map_err(|_| crate::journal_store::ERROR)?;
            if page.is_empty() {
                return Ok(());
            }
            for (id, operation) in page {
                cursor = id;
                self.revisions = crate::journal_store::Revisions::default();
                self.records.external_imports = self
                    .catalog
                    .read(|tx| {
                        self.revisions
                            .select(tx, |r: &ImportJournal| r.staging_operation == operation)
                    })
                    .map_err(|_| crate::journal_store::ERROR)?;
                let previous = self.records.external_imports.clone();
                for record in &mut self.records.external_imports {
                    *record = if record.phase == ImportPhase::Prepared {
                        record.cancel_before_submission()?
                    } else {
                        record.recover()
                    };
                }
                self.persist_import_recovery(&previous)?;
                self.release_terminal_import_staging(&operation).await?;
            }
        }
    }

    pub(super) fn cancel_prepared_imports(&mut self, operation: &str) -> Result<(), String> {
        let previous = self.records.external_imports.clone();
        for record in &mut self.records.external_imports {
            if record.staging_operation == operation && record.phase == ImportPhase::Prepared {
                *record = record.cancel_before_submission()?;
            }
        }
        self.persist_import_recovery(&previous)
    }

    fn persist_import_recovery(&mut self, previous: &[ImportJournal]) -> Result<(), String> {
        for (old, row) in previous.iter().zip(self.records.external_imports.clone()) {
            if *old != row
                && let Err(e) = self.save_row(&row, false, &[])
            {
                self.records.external_imports = self
                    .catalog
                    .read(|tx| {
                        self.revisions.select(tx, |r: &ImportJournal| {
                            r.staging_operation == row.staging_operation
                        })
                    })
                    .map_err(|_| crate::journal_store::ERROR)?;
                return Err(e);
            }
        }
        Ok(())
    }

    pub(super) async fn release_terminal_import_staging(
        &self,
        operation: &str,
    ) -> Result<(), String> {
        let records: Vec<_> = self
            .records
            .external_imports
            .iter()
            .filter(|record| record.staging_operation == operation)
            .collect();
        if !records.is_empty() && records.iter().all(|record| !record.retains_staged_bytes()) {
            let _: serde_json::Value = io(
                self.ctx,
                ShellOperation::ReleaseImportStaging {
                    operation: operation.into(),
                },
            )
            .await?;
        }
        Ok(())
    }
}
