use super::{LibrarySnapshot, Provider, Runtime};
use suwop_repository::{CommitError, ScanEnd};

impl Runtime<'_> {
    pub(super) fn begin_refresh(&self) -> Result<(), String> {
        self.catalog
            .write(|tx| {
                tx.scope(Provider::Apple, &self.roster.apple_scope)?;
                if !self.roster.immich_connections.is_empty() {
                    for header in tx.read().scope_headers()? {
                        if header.provider == Provider::Immich
                            && !self
                                .roster
                                .immich_connections
                                .iter()
                                .any(|a| a.scope == header.name)
                            && self.session.as_ref().is_none_or(|s| s.scope != header.name)
                        {
                            tx.forget_inventory(header.provider, &header.name)?;
                        }
                    }
                }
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

    pub(super) fn begin_remote(
        &self,
        provider: Provider,
        name: &str,
    ) -> Result<suwop_repository::ScanId, String> {
        let scan = self
            .catalog
            .write(|tx| {
                let scope = tx.scope(provider, name)?;
                tx.set_full_access(scope, false)?;
                tx.begin_scan(scope)
            })
            .map_err(|_| crate::session::STORAGE_ERROR)?
            .value;
        self.access.invalidate_scope(provider, name);
        Ok(scan)
    }

    pub(super) fn finish_remote(
        &self,
        scan: suwop_repository::ScanId,
        provider: Provider,
        scope: &str,
        access: crate::domain::ScanAccess,
        now: f64,
    ) -> Result<(), String> {
        self.check_content_generation(&[])?;
        self.finish_listing(
            scan,
            &ScanEnd::Full {
                access,
                scanned_at: now,
                token: None,
            },
            false,
        )
        .map_err(|_| crate::session::STORAGE_ERROR)?;
        self.access.grant(&LibrarySnapshot {
            provider,
            scope: scope.into(),
            access,
            assets: Vec::new(),
            scanned_at: Some(now),
        });
        Ok(())
    }

    pub(super) fn finish_listing(
        &self,
        scan: suwop_repository::ScanId,
        end: &ScanEnd,
        apple: bool,
    ) -> Result<(), CommitError> {
        loop {
            if self
                .catalog
                .write(|tx| {
                    let report = tx.finish_scan(scan, end)?;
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
    }
    #[cfg(test)]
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
            self.finish_listing(scan, &end, apple)
        })();
        if result.is_err() {
            self.catalog.write(|tx| tx.cancel_scan(scan))?;
        }
        result
    }
}

impl Runtime<'_> {
    pub(super) fn selected_snapshots(
        &self,
        keys: &[crate::domain::AssetKey],
    ) -> Result<Vec<LibrarySnapshot>, String> {
        self.catalog
            .read(|tx| {
                let mut rows: Vec<LibrarySnapshot> = Vec::new();
                let mut seen = std::collections::BTreeSet::new();
                for key in keys {
                    let Some(id) = tx.visible_id(key, true)? else {
                        continue;
                    };
                    if !seen.insert(id) {
                        continue;
                    }
                    for member in tx.photo_members(id, true)? {
                        let asset = member.asset;
                        let provider = asset.key.provider;
                        let scope = &asset.key.scope;
                        let access = self.access.access(provider, scope);
                        if !member.operable || access == crate::domain::ScanAccess::Unavailable {
                            continue;
                        }
                        if let Some(row) = rows
                            .iter_mut()
                            .find(|s| s.provider == provider && s.scope == *scope)
                        {
                            row.assets.push(asset);
                        } else {
                            rows.push(LibrarySnapshot {
                                provider,
                                scope: scope.clone(),
                                access,
                                scanned_at: None,
                                assets: vec![asset],
                            });
                        }
                    }
                }
                Ok(rows)
            })
            .map_err(|_| crate::session::STORAGE_ERROR.into())
    }
}
