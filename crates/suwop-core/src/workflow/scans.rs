use super::{LibrarySnapshot, Provider, Runtime};
use suwop_catalog::{CommitError, ScanEnd};

impl Runtime<'_> {
    pub(super) fn begin_refresh(&self) -> Result<(), String> {
        self.catalog
            .write(|tx| {
                tx.scope(Provider::Apple, &self.roster.apple_scope)?;
                for account in &self.roster.immich_connections {
                    tx.scope(Provider::Immich, &account.scope)?;
                }
                if let Some(session) = &self.session {
                    tx.scope(Provider::Immich, &session.scope)?;
                }
                for account in &self.roster.amazon_connections {
                    tx.scope(Provider::Amazon, &account.scope)?;
                }
                Ok(())
            })
            .map_err(|_| crate::session::STORAGE_ERROR)?;
        Ok(())
    }

    pub(super) fn store_listing(
        &self,
        snapshot: &LibrarySnapshot,
        now: f64,
    ) -> Result<(), CommitError> {
        let apple = snapshot.provider == Provider::Apple;
        let scan = self
            .catalog
            .write(|tx| {
                let scope = tx.scope(snapshot.provider, &snapshot.scope)?;
                tx.begin_scan(scope)
            })?
            .value;
        let end = ScanEnd::Full {
            access: snapshot.access,
            scanned_at: snapshot.scanned_at.unwrap_or(now),
            token: None,
        };
        let result = (|| {
            for batch in snapshot.assets.chunks(512) {
                self.catalog.write(|tx| tx.scan_batch(scan, batch, &[]))?;
            }
            loop {
                if self
                    .catalog
                    .write(|tx| {
                        let report = tx.finish_scan(scan, &end)?;
                        if report.finished && apple {
                            tx.set_apple_gate(true)?;
                        }
                        Ok(report.finished)
                    })?
                    .value
                {
                    return Ok(());
                }
            }
        })();
        if result.is_err() {
            self.catalog.write(|tx| tx.cancel_scan(scan))?;
        }
        result
    }
}
