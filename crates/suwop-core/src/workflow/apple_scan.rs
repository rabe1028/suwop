//! A cold start and a full scan expose only witnessed rows until commit.
//! An authorized incremental refresh can update a previously opened inventory.
use super::{
    Ability, Event, ListRequest, ListResult, Provider, Runtime, STORAGE_ERROR, ScanAccess,
    ShellOperation, StoredAsset, io,
};
use crate::provider::{APPLE_PAGE, ApplePage};
use suwop_repository::{ChangeToken, ScanEnd, ScanId, StoreError};

#[derive(serde::Deserialize)]
struct Batch {
    assets: Vec<StoredAsset>,
    #[serde(default)]
    absent: Vec<String>,
    #[serde(default)]
    metadata: Vec<crate::metadata::AssetMetadataEntry>,
    done: bool,
}

const MAX_CHANGES: u32 = 10_000;

/// Rebuilding the provisional layout visits every visible row. Publish the
/// first page immediately and grow the interval with the visible collection.
/// Every page still updates `scan_seen` and the count. Close, failures and
/// authority changes invalidate the view independently of this schedule.
#[derive(Default)]
struct PreviewSchedule {
    next: usize,
}

impl PreviewSchedule {
    fn due(&mut self, count: usize) -> bool {
        if count < self.next {
            return false;
        }
        self.next = count.saturating_mul(2);
        true
    }
}

pub(super) enum ScanError {
    Superseded,
    Failed(String),
}

impl From<String> for ScanError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<&str> for ScanError {
    fn from(message: &str) -> Self {
        Self::Failed(message.to_owned())
    }
}

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Changes {
    FullRequired,
    Unchanged,
    Delta { scan: String, token: String },
}

impl Runtime<'_> {
    async fn apple_changes(&self) -> Result<Changes, String> {
        if !super::APPLE_HISTORY_ENABLED {
            return Ok(Changes::FullRequired);
        }
        let scope = &self.roster.apple_scope;
        let token = self
            .catalog
            .read(|tx| tx.apple_change_token(scope))
            .map_err(|_| STORAGE_ERROR)?;
        let Some(token) = token else {
            return Ok(Changes::FullRequired);
        };
        let Ok(since) = String::from_utf8(token.0) else {
            self.access.revoke(&self.catalog, Some(Provider::Apple))?;
            return Ok(Changes::FullRequired);
        };
        let changes = io(
            self.ctx,
            ShellOperation::AppleChanges {
                scope: scope.clone(),
                since,
                max_changes: MAX_CHANGES,
            },
        )
        .await?;
        if matches!(changes, Changes::FullRequired) {
            self.access.revoke(&self.catalog, Some(Provider::Apple))?;
        }
        Ok(changes)
    }

    fn authorized_header(&self) -> super::LibrarySnapshot {
        super::LibrarySnapshot {
            provider: Provider::Apple,
            scope: self.roster.apple_scope.clone(),
            access: ScanAccess::Full,
            assets: vec![],
            scanned_at: None,
        }
    }

    pub(super) async fn stream_apple(
        &self,
        permission: bool,
        now: f64,
        observing: bool,
    ) -> Result<(), ScanError> {
        match self.apple_changes().await? {
            Changes::Unchanged => {
                self.check_scan_generation()?;
                if self
                    .access
                    .access(Provider::Apple, &self.roster.apple_scope)
                    == ScanAccess::Full
                {
                    return Ok(());
                }
                self.catalog
                    .write(|tx| {
                        let scope = tx.scope(Provider::Apple, &self.roster.apple_scope)?;
                        tx.set_full_access(scope, true)?;
                        tx.set_apple_gate(true)
                    })
                    .map_err(|_| STORAGE_ERROR)?;
                self.access.grant(&self.authorized_header());
                return Ok(());
            }
            Changes::Delta { scan, token } => {
                return self
                    .ingest_apple(
                        ApplePage {
                            page: self.authorized_header(),
                            scan: Some(scan),
                            token: Some(token),
                            metadata: vec![],
                        },
                        now,
                        true,
                        observing,
                    )
                    .await;
            }
            Changes::FullRequired => {}
        }
        let registry = self.registry();
        let backend = registry
            .listing(Provider::Apple)
            .ok_or_else(|| registry.missing(Provider::Apple, Ability::Listing))?;
        let first = match backend
            .list(self.read_io(), ListRequest { permission, now })
            .await
            .map_err(String::from)?
        {
            ListResult::Deferred => {
                return self
                    .access
                    .revoke(&self.catalog, Some(Provider::Apple))
                    .map_err(Into::into);
            }
            ListResult::Apple(first) => first,
            _ => return Err(STORAGE_ERROR.into()),
        };
        // A complete, single-page manual refresh in an authorized session
        // reconciles existing selections atomically. There is no provisional
        // read window. Never carry selection across a permission change.
        if first.scan.is_none() && first.page.access == ScanAccess::Unavailable {
            return self
                .access
                .revoke(&self.catalog, Some(Provider::Apple))
                .map_err(Into::into);
        }
        self.ingest_apple(first, now, false, observing).await
    }

    async fn ingest_apple(
        &self,
        first: ApplePage,
        now: f64,
        delta: bool,
        observing: bool,
    ) -> Result<(), ScanError> {
        let mut started = None;
        let handle = first.scan.clone();
        let mut result = self
            .consume_apple(first, now, delta, &mut started, observing)
            .await;
        if let Some(scan) = handle {
            // Do not rely on dropping a Rust future to release the native fetch result.
            let closed: Result<(), String> = io(
                self.ctx,
                ShellOperation::AppleScanClose {
                    scope: self.roster.apple_scope.clone(),
                    scan,
                },
            )
            .await;
            if let Err(error) = closed {
                result = Err(error.into());
            }
        }
        self.ctx
            .send_event(Event::AppleScanProgress { generations: None });
        let Some(scan) = started else {
            return result.map(|_| ());
        };
        let committed = result.and_then(|(header, end)| {
            self.check_scan_generation()?;
            self.finish_listing(scan, &end, true)
                .map_err(|_| STORAGE_ERROR)?;
            self.access.grant(&header);
            if !observing {
                self.progress("Apple Photos の一覧を取得しました。");
            }
            Ok(())
        });
        if committed.is_err() && self.catalog.write(|tx| tx.cancel_scan(scan)).is_err() {
            self.access.mark_uncertain();
        }
        committed
    }

    fn check_scan_generation(&self) -> Result<(), ScanError> {
        self.check_ordinary_generation()?;
        self.read_io()
            .check_apple()
            .map_err(|_| ScanError::Superseded)
    }

    async fn consume_apple(
        &self,
        first: ApplePage,
        now: f64,
        delta: bool,
        started: &mut Option<ScanId>,
        observing: bool,
    ) -> Result<(super::LibrarySnapshot, ScanEnd), ScanError> {
        let ApplePage {
            mut page,
            scan: handle,
            token,
            metadata,
        } = first;
        self.check_scan_generation()?;
        if page.provider != Provider::Apple
            || page.scope != self.roster.apple_scope
            || page.access == ScanAccess::Unavailable
            || handle
                .as_ref()
                .is_some_and(|h| h.is_empty() || h.len() > 128)
            || token
                .as_ref()
                .is_some_and(|t| t.is_empty() || t.len() > 65536)
        {
            return Err(STORAGE_ERROR.into());
        }
        if (!delta && handle.is_some()) || page.access != ScanAccess::Full {
            self.access.revoke(&self.catalog, Some(Provider::Apple))?;
        }
        let scan = self
            .catalog
            .write(|tx| {
                let scope = tx.scope(Provider::Apple, &page.scope)?;
                if delta {
                    tx.begin_scan(scope)
                } else {
                    tx.begin_apple_full_scan(scope)
                }
            })
            .map_err(|_| STORAGE_ERROR)?
            .value;
        *started = Some(scan);
        let mut first_batch = (!delta).then(|| Batch {
            assets: std::mem::take(&mut page.assets),
            absent: vec![],
            metadata,
            done: handle.is_none(),
        });
        let mut count = 0usize;
        let mut previews = PreviewSchedule::default();
        loop {
            let mut batch = if let Some(first) = first_batch.take() {
                first
            } else {
                io(
                    self.ctx,
                    ShellOperation::AppleScanNext {
                        scope: page.scope.clone(),
                        scan: handle.clone().ok_or(STORAGE_ERROR)?,
                        limit: APPLE_PAGE,
                    },
                )
                .await?
            };
            self.check_scan_generation()?;
            let size = batch.assets.len() + batch.absent.len();
            count += size;
            if size > APPLE_PAGE as usize
                || (!batch.done && size == 0)
                || (!delta && !batch.absent.is_empty())
                || (delta && count > MAX_CHANGES as usize)
            {
                return Err(STORAGE_ERROR.into());
            }
            self.apply_apple_batch(scan, &page.scope, &mut batch, delta)?;
            if batch.done {
                break;
            }
            if !delta && previews.due(count) {
                self.ctx.send_event(Event::AppleScanProgress {
                    generations: Some((self.started_generation, self.started_ordinary_generation)),
                });
            }
            if !observing {
                self.ctx.send_event(Event::FetchProgress {
                    status: format!("Apple Photos の一覧を確認中: {count} 件"),
                });
            }
        }
        if delta {
            let token = ChangeToken(token.ok_or(STORAGE_ERROR)?.into_bytes());
            return Ok((page, ScanEnd::Delta { token }));
        }
        let end = ScanEnd::Full {
            access: page.access,
            scanned_at: page.scanned_at.unwrap_or(now),
            token: token
                .filter(|_| page.access == ScanAccess::Full)
                .map(|value| ChangeToken(value.into_bytes())),
        };
        Ok((page, end))
    }

    fn apply_apple_batch(
        &self,
        scan: ScanId,
        scope: &str,
        batch: &mut Batch,
        delta: bool,
    ) -> Result<(), String> {
        batch
            .metadata
            .retain(|entry| entry.key.provider == Provider::Apple && entry.key.scope == scope);
        self.catalog
            .write(|tx| {
                let mut edited = Vec::new();
                for asset in &mut batch.assets {
                    if asset.key.provider != Provider::Apple || asset.key.scope != scope {
                        return Err(StoreError::Invalid);
                    }
                    if let Some(old) = tx.read().asset(&asset.key)? {
                        if old.revision != asset.revision {
                            if let Some((_, pk)) = tx.read().visible_identity(&asset.key, true)? {
                                edited.push(pk);
                            }
                            continue;
                        }
                        for resource in &mut asset.resources {
                            if let Some(cached) = old.resources.iter().find(|r| {
                                r.id == resource.id
                                    && r.name == resource.name
                                    && r.role == resource.role
                            }) {
                                resource.sha1.clone_from(&cached.sha1);
                                resource.bytes = cached.bytes;
                            }
                        }
                    }
                }
                crate::app::auto_index::changed(tx, &edited)?;
                if delta {
                    // A delta cannot prove a full inventory. Keep its rows
                    // out of the provisional full-scan visibility set.
                    tx.scan_batch(scan, &[], &batch.absent)?;
                    let scope = tx.scope(Provider::Apple, scope)?;
                    tx.upsert_assets(scope, &batch.assets, suwop_repository::Upsert::Scan)?;
                } else {
                    tx.scan_batch(scan, &batch.assets, &[])?;
                }
                tx.put_metadata(&batch.metadata)
            })
            .map_err(|_| STORAGE_ERROR)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewSchedule;

    #[test]
    fn provisional_layout_work_is_linear_even_for_short_pages() {
        for stride in [1, 47, 256] {
            let mut schedule = PreviewSchedule::default();
            assert!(schedule.due(32));
            let mut visits = 32;
            for n in (32 + stride..100_000).step_by(stride) {
                if schedule.due(n) {
                    visits += n;
                    assert!(visits < 2 * n);
                }
            }
            assert!(visits >= 50_000);
        }
    }
}
