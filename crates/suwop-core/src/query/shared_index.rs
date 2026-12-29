//! Cross-device work avoidance only. No imported bytes can populate resource
//! checksums, authorize a write, or be re-exported as local observations.
use super::{AssetKey, Provider, ReadTx, Result, SessionSnapshot, StoreError, StoredAsset};
use crate::domain::{ScanAccess, hex};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct IndexTicket {
    pub local: String,
    pub stamp: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct IndexExport {
    pub after: i64,
}

#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct IndexPage {
    pub rows: Vec<IndexTicket>,
    pub more: Option<i64>,
    pub reused: u32,
}

// PhotoKit's local resource IDs and resource order are device-specific.
fn stamp(asset: &StoredAsset) -> Result<String> {
    let mut parts: Vec<_> = asset.originals().map(|r| (r.role as u8, &r.name)).collect();
    parts.sort_unstable();
    let times = [asset.captured_at, asset.modified_at].map(|t| t.map(f64::round));
    Ok(hex(&Sha256::digest(serde_json::to_vec(&(times, parts))?)))
}

impl IndexExport {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _: u64) -> Result<IndexPage> {
        let apple = tx
            .kv::<String>("apple.scope")?
            .ok_or(StoreError::Invalid)?
            .value;
        if self.after < 0
            || !s.ready
            || !s.apple_ok
            || s.gate.library_blocked
            || !s.roster.iter().any(|(p, name, grant)| {
                *p == Provider::Apple && *name == apple && *grant == ScanAccess::Full
            })
        {
            return Err(StoreError::Invalid);
        }
        let page = tx.apple_copy_page(&apple, self.after, false, "")?;
        let more = page.last().filter(|_| page.len() == 128).map(|r| r.0);
        let mut rows = vec![];
        for (_, key) in page {
            if let Some(a) = tx.asset(&key)?
                && super::copy::source_ok(tx, &a)?
                && (a.fingerprints_complete()
                    || tx.past_mark(&key)?
                    || crate::app::apple_hints::shown(tx, s, Some(&a))?)
            {
                rows.push(IndexTicket {
                    local: key.asset_id,
                    stamp: stamp(&a)?,
                });
            }
        }
        let reused = if self.after == 0 {
            tx.shared_count(&apple)?
        } else {
            0
        };
        Ok(IndexPage { rows, more, reused })
    }
}

pub(crate) fn accept(
    tx: &mut suwop_repository::WriteTx<'_>,
    scope: &str,
    rows: &[IndexTicket],
    clear: bool,
) -> Result<()> {
    if rows.len() > 128 || clear && !rows.is_empty() {
        return Err(StoreError::Invalid);
    }
    if clear {
        return tx.clear_shared_index();
    }
    for row in rows {
        let key = AssetKey {
            provider: Provider::Apple,
            scope: scope.to_owned(),
            asset_id: row.local.clone(),
        };
        if let Some(a) = tx.read().asset(&key)?
            && !a.fingerprints_complete()
            && super::copy::source_ok(&tx.read(), &a)?
            && stamp(&a)? == row.stamp
        {
            tx.defer_shared(&a)?;
        }
    }
    Ok(())
}
