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
    #[serde(default)]
    pub auto_copies: Vec<super::CopyStatus>,
    pub apple_access: ScanAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_access: Option<ScanAccess>,
    pub destinations: Vec<crate::browser::GalleryDestination>,
    pub pending_apple_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_progress: Option<crate::app::apple_hints::HintProgress>,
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
    pub visibility_action: Option<crate::immich_visibility::ImmichVisibilityActionHint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apple_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_index: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub past_index: Option<bool>,
    pub live_candidate: bool,
    pub archive_action: Option<crate::immich_archive::ImmichArchiveActionHint>,
}
use crate::{
    domain::{LibrarySnapshot, ScanAccess},
    privacy::PublishedLibrary,
};
pub(super) fn roster(tx: &ReadTx<'_>, s: &SessionSnapshot) -> Result<PublishedLibrary> {
    let state = tx.connections::<crate::workflow::roster::Roster>()?;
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
        let access = |provider, scope: &str| {
            library
                .snapshots
                .iter()
                .find(|r| r.provider == provider && r.scope == scope)
                .map_or(ScanAccess::Unavailable, |r| r.access)
        };
        let apple_access = access(Provider::Apple, &library.apple_scope);
        let immich_access = s
            .immich
            .as_ref()
            .map(|(scope, _)| access(Provider::Immich, scope));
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
            auto_copies: super::copy::statuses(tx, s, &library.apple_scope)?,
            hint_progress: if apple_access == ScanAccess::Full {
                crate::app::apple_hints::progress(tx, s)?
            } else {
                None
            },
            apple_access,
            immich_access,
            destinations: crate::browser::gallery_destinations(&library),
            pending_apple_count,
            scopes,
        })
    }
}
impl AssetRecord {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, _seq: u64) -> Result<AssetReply> {
        use crate::immich_visibility;
        let asset = if tx.visible_id(&self.key, s.apple_ok)?.is_some() {
            tx.asset(&self.key)?
        } else {
            None
        };
        let current = s
            .immich
            .as_ref()
            .filter(|(scope, _)| scope == &self.key.scope);
        let remote = asset.as_ref().filter(|a| {
            a.key.provider == Provider::Immich
                && s.roster.iter().any(|(p, scope, access)| {
                    *p == Provider::Immich
                        && scope == &a.key.scope
                        && *access != ScanAccess::Unavailable
                })
        });
        let visibility_action = remote.map(|a| {
            let mut hint = immich_visibility::hint(a, false);
            if let Some(availability) = s.gate.visibility.filter(|_| current.is_some()) {
                immich_visibility::gate_write_hint(&mut hint, availability);
            } else {
                immich_visibility::unavailable_write_hint(&mut hint);
            }
            hint
        });
        let archive_action = remote
            .filter(|_| current.is_some())
            .map(|a| crate::immich_archive::archive_hint(a, s.gate.archive_available));
        let live_candidate = s.gate.live_available
            && current.is_some()
            && remote.is_some_and(|a| {
                crate::immich::valid_id(&a.key.asset_id).is_ok()
                    && a.resources
                        .iter()
                        .any(|r| r.role == crate::domain::ResourceRole::LiveVideo)
            });
        let apple_hint = crate::app::apple_hints::shown(tx, s, asset.as_ref())?.then_some(true);
        let mut past_index = None;
        let shared_index = if let Some(a) = &asset
            && a.key.provider == Provider::Apple
            && s.roster.iter().any(|(p, name, grant)| {
                *p == Provider::Apple && name == &a.key.scope && *grant == ScanAccess::Full
            })
            && !a.fingerprints_complete()
        {
            past_index = tx.past_mark(&a.key)?.then_some(true);
            (past_index.is_none() && tx.shared_mark(&a.key)?).then_some(true)
        } else {
            None
        };
        Ok(AssetReply {
            asset,
            visibility_action,
            apple_hint,
            shared_index,
            past_index,
            live_candidate,
            archive_action,
        })
    }
}
