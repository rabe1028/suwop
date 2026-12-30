use std::collections::{BTreeMap, BTreeSet};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum Provider {
    Apple,
    Immich,
    Amazon,
}

impl Provider {
    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::Apple => Self::Immich,
            Self::Immich | Self::Amazon => Self::Apple,
        }
    }
    #[must_use]
    pub const fn stored(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Apple),
            1 => Some(Self::Immich),
            2 => Some(Self::Amazon),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssetKey {
    pub provider: Provider,
    pub scope: String,
    #[serde(rename = "assetID")]
    pub asset_id: String,
}
impl AssetKey {
    #[must_use]
    pub fn id(&self) -> String {
        format!("{:?}|{}|{}", self.provider, self.scope, self.asset_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ResourceRole {
    Image,
    RawImage,
    Video,
    LiveVideo,
    Auxiliary,
}
impl ResourceRole {
    #[must_use]
    pub fn is_original(self) -> bool {
        self != Self::Auxiliary
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoResource {
    pub id: String,
    pub name: String,
    pub role: ResourceRole,
    pub sha1: Option<String>,
    pub bytes: Option<u64>,
}

/// Apple physical-asset visibility is independent of content revision evidence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum AppleVisibility {
    #[default]
    Unknown,
    Visible,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ImmichVisibility {
    Timeline,
    Archive,
    Locked,
}

/// Fresh Immich stack knowledge; legacy snapshots do not establish absence.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ImmichStackState {
    #[default]
    Unknown,
    Unstacked,
    Stacked,
}

/// Server-declared membership, used only to group already visible assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImmichStackMembership {
    pub id: String,
    pub primary_asset_id: String,
    pub asset_count: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StoredAsset {
    /// Opaque parent-only observation fence for Immich People reads. Full
    /// revision and original evidence remain authoritative for every operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_parent_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_visibility: Option<ImmichVisibility>,
    #[serde(default)]
    pub immich_stack: ImmichStackState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub immich_stack_membership: Option<ImmichStackMembership>,
    #[serde(default)]
    pub apple_visibility: AppleVisibility,
    pub key: AssetKey,
    pub name: String,
    pub captured_at: Option<f64>,
    pub modified_at: Option<f64>,
    pub revision: String,
    pub resources: Vec<PhotoResource>,
    pub is_favorite: bool,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub inventory_complete: bool,
    pub is_offline: bool,
    pub deletion_blockers: Vec<String>,
}
impl StoredAsset {
    #[must_use]
    pub fn content_visible(&self) -> bool {
        self.key.provider != Provider::Apple || self.apple_visibility == AppleVisibility::Visible
    }

    /// Visibility authorizes current reads, but is not part of persisted original evidence.
    #[must_use]
    pub fn same_content_evidence(&self, other: &Self) -> bool {
        let mut evidence = self.clone();
        evidence.apple_visibility = other.apple_visibility;
        evidence.immich_visibility = other.immich_visibility;
        // This derived read-only lookup token cannot alter content/receipt identity.
        evidence
            .immich_parent_revision
            .clone_from(&other.immich_parent_revision);
        evidence == *other
    }
    pub fn originals(&self) -> impl Iterator<Item = &PhotoResource> {
        self.resources.iter().filter(|r| r.role.is_original())
    }
    #[must_use]
    pub fn fingerprints_complete(&self) -> bool {
        !self.is_offline
            && self.inventory_complete
            && self.originals().next().is_some()
            && self
                .originals()
                .all(|r| normalize_sha1(r.sha1.as_deref()).is_some())
    }
    #[must_use]
    pub fn checksums(&self) -> BTreeSet<String> {
        self.originals()
            .filter_map(|r| normalize_sha1(r.sha1.as_deref()))
            .collect()
    }
}

#[must_use]
pub fn normalize_sha1(input: Option<&str>) -> Option<String> {
    let value = input?;
    if value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(value.to_ascii_lowercase());
    }
    let bytes = STANDARD.decode(value).ok()?;
    (bytes.len() == 20).then(|| hex(&bytes))
}
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ScanAccess {
    Full,
    Limited,
    Unavailable,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct LibrarySnapshot {
    pub provider: Provider,
    pub scope: String,
    pub assets: Vec<StoredAsset>,
    pub access: ScanAccess,
    pub scanned_at: Option<f64>,
}
impl LibrarySnapshot {
    #[must_use]
    pub fn unique_in_scope<'a>(
        snapshots: &'a [Self],
        provider: Provider,
        scope: &str,
    ) -> Option<&'a Self> {
        let mut matching = snapshots
            .iter()
            .filter(|snapshot| snapshot.provider == provider && snapshot.scope == scope);
        let snapshot = matching.next()?;
        matching.next().is_none().then_some(snapshot)
    }

    #[must_use]
    pub fn full_in_scope<'a>(
        snapshots: &'a [Self],
        provider: Provider,
        scope: &str,
    ) -> Option<&'a Self> {
        Self::unique_in_scope(snapshots, provider, scope)
            .filter(|snapshot| snapshot.access == ScanAccess::Full)
    }

    #[must_use]
    pub fn readable_in_scope<'a>(
        snapshots: &'a [Self],
        provider: Provider,
        scope: &str,
    ) -> Option<&'a Self> {
        Self::unique_in_scope(snapshots, provider, scope)
            .filter(|snapshot| snapshot.access != ScanAccess::Unavailable)
    }

    #[must_use]
    pub fn unique_assets(
        &self,
        selected: impl Fn(&AssetKey) -> bool,
    ) -> BTreeMap<&AssetKey, &StoredAsset> {
        let mut assets = BTreeMap::new();
        let mut duplicates = BTreeSet::new();
        for asset in &self.assets {
            let key = &asset.key;
            if key.provider == self.provider
                && key.scope == self.scope
                && selected(key)
                && assets.insert(key, asset).is_some()
            {
                duplicates.insert(key);
            }
        }
        assets.retain(|key, _| !duplicates.contains(key));
        assets
    }

    #[must_use]
    pub fn gallery_includes(&self, asset: &StoredAsset) -> bool {
        asset.content_visible()
            && asset.key.provider == self.provider
            && asset.key.scope == self.scope
    }

    #[must_use]
    pub fn completely_indexed(&self) -> bool {
        self.access == ScanAccess::Full
            && self.scanned_at.is_some()
            && self.assets.iter().all(StoredAsset::fingerprints_complete)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum Presence {
    Amazon,
    Multiple,
    Both,
    AppleOnly,
    ImmichOnly,
    Partial,
    Unverified,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct UnifiedPhoto {
    pub assets: Vec<StoredAsset>,
    pub presence: Presence,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FileSignature {
    pub sha256: String,
    pub bytes: u64,
}
impl FileSignature {
    #[must_use]
    pub fn valid(&self) -> bool {
        self.bytes > 0
            && self.sha256.len() == 64
            && self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TransferIntent {
    #[default]
    Copy,
    Move,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TransferPhase {
    Copying,
    Copied,
    DeletingSource,
    Moved,
    DeletionUncertain,
}
impl TransferPhase {
    /// These phases must be durable before the native write they announce.
    #[must_use]
    pub fn announces_native_write(self) -> bool {
        matches!(self, Self::Copying | Self::DeletingSource)
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TransferReceipt {
    pub id: String,
    pub created_at: f64,
    pub phase: TransferPhase,
    #[serde(default)]
    pub intent: TransferIntent,
    pub source: Vec<StoredAsset>,
    pub destination: Vec<StoredAsset>,
    pub destination_provider: Provider,
    pub destination_scope: String,
    pub signatures: BTreeSet<FileSignature>,
}
impl TransferReceipt {
    #[must_use]
    pub fn move_blockers(&self) -> Vec<String> {
        let mut blockers: BTreeSet<_> = self
            .source
            .iter()
            .flat_map(|a| a.deletion_blockers.clone())
            .collect();
        if self.intent != TransferIntent::Move {
            blockers.insert("コピーとして開始した履歴から元を削除することはできません".into());
        }
        if self.phase != TransferPhase::Copied {
            blockers.insert("移動準備が完了していません".into());
        }
        blockers.into_iter().collect()
    }
}
