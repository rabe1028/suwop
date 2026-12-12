//! Terminate only work which durable storage proves was never submitted.
use super::{ImportJournal, ImportPhase, Runtime, ShellOperation, io};

impl Runtime<'_> {
    pub(in crate::workflow) async fn recover_imports(&mut self) -> Result<(), String> {
        let previous = self.state.external_imports.clone();
        for record in &mut self.state.external_imports {
            *record = if record.phase == ImportPhase::Prepared {
                record.cancel_before_submission()?
            } else {
                record.recover()
            };
        }
        self.persist_import_recovery(&previous)?;
        let operations: std::collections::BTreeSet<_> = self
            .state
            .external_imports
            .iter()
            .map(|record| record.staging_operation.clone())
            .collect();
        for operation in operations {
            self.release_terminal_import_staging(&operation).await?;
        }
        Ok(())
    }

    pub(super) fn cancel_prepared_imports(&mut self, operation: &str) -> Result<(), String> {
        let previous = self.state.external_imports.clone();
        for record in &mut self.state.external_imports {
            if record.staging_operation == operation && record.phase == ImportPhase::Prepared {
                *record = record.cancel_before_submission()?;
            }
        }
        self.persist_import_recovery(&previous)
    }

    fn persist_import_recovery(&mut self, previous: &[ImportJournal]) -> Result<(), String> {
        for (old, row) in previous.iter().zip(self.state.external_imports.clone()) {
            if *old != row
                && let Err(e) = self.save_row(&row, false, &[])
            {
                self.state.external_imports = self
                    .catalog
                    .read(|tx| self.revisions.rows(tx))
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
            .state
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
