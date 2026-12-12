use super::{
    AssetKey, GalleryDestinationKey, Provider, ReadTx, Result, SessionSnapshot, StoredAsset, masks,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummary {}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LibraryInfo {
    pub destinations: Vec<crate::browser::GalleryDestination>,
    pub pending_apple_count: u32,
    pub scopes: Vec<ScopeCount>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ScopeCount {
    pub key: GalleryDestinationKey,
    pub count: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetRecord {
    pub key: AssetKey,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetReply {
    pub asset: Option<StoredAsset>,
}
use crate::{
    domain::{LibrarySnapshot, ScanAccess},
    privacy::PublishedLibrary,
};
pub(super) fn roster(tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<PublishedLibrary> {
    let state = tx.connections::<crate::app::SavedLibrary>()?;
    let (current, full) = masks(tx, s)?;
    let snapshots = tx
        .scope_headers()?
        .into_iter()
        .map(|r| {
            let bit = 1 << r.bit;
            let access = if full & bit != 0 {
                ScanAccess::Full
            } else if current & bit != 0 {
                ScanAccess::Limited
            } else {
                ScanAccess::Unavailable
            };
            LibrarySnapshot {
                provider: r.provider,
                scope: r.name,
                access,
                scanned_at: r.date,
                assets: vec![],
            }
        })
        .collect();
    Ok(PublishedLibrary {
        apple_scope: tx
            .kv::<String>("apple.scope")?
            .map_or_else(String::new, |v| v.value),
        snapshots,
        connection: state.connection,
        immich_connections: state.immich_connections,
        amazon_connections: state.amazon_connections,
        connection_names: state.connection_names,
        ..Default::default()
    })
}
impl LibrarySummary {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<LibraryInfo> {
        let mut library = roster(tx, s)?;
        let mut pending_apple_count = 0;
        let scopes = tx
            .scope_rows(s.apple_ok)?
            .into_iter()
            .map(|r| {
                if matches!(r.provider, Provider::Apple | Provider::Amazon) {
                    pending_apple_count += r.pending;
                }
                if r.count > 0
                    && let Some(scope) = library
                        .snapshots
                        .iter_mut()
                        .find(|a| a.provider == r.provider && a.scope == r.name)
                    && scope.access == ScanAccess::Unavailable
                {
                    scope.access = ScanAccess::Limited;
                }
                ScopeCount {
                    key: GalleryDestinationKey {
                        provider: r.provider,
                        scope: r.name,
                    },
                    count: r.count,
                }
            })
            .collect();
        Ok(LibraryInfo {
            destinations: crate::browser::gallery_destinations(&library),
            pending_apple_count,
            scopes,
        })
    }
}
impl AssetRecord {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<AssetReply> {
        Ok(AssetReply {
            asset: if tx.visible_id(&self.key, s.apple_ok)?.is_some() {
                tx.asset(&self.key)?
            } else {
                None
            },
        })
    }
}
