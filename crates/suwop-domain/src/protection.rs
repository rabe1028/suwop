use crate::model::{
    AssetKey, ImmichStackState, Provider, ResourceRole, StoredAsset, TransferIntent, TransferPhase,
    hex, normalize_sha1,
};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FenceKind {
    AppProtected,
    LiveHeld,
    MetadataIntentHold,
    AppleVisibility,
    ImmichVisibility,
    TrashPending,
    UncertainSource,
    DeletingSource,
    // A verified in-flight edit needs ordinary readback but excludes other writers.
    MetadataInFlight,
}
impl FenceKind {
    /// Copying never deletes, so a source whose own deletion is unsettled may
    /// still be copied. A Move could issue that deletion again.
    #[must_use]
    pub fn blocks_transfer_from(self, intent: TransferIntent) -> bool {
        intent != TransferIntent::Copy
            || !matches!(self, Self::UncertainSource | Self::DeletingSource)
    }

    #[must_use]
    pub fn on_transfer_source(phase: TransferPhase) -> Option<Self> {
        match phase {
            TransferPhase::DeletingSource => Some(Self::DeletingSource),
            TransferPhase::DeletionUncertain => Some(Self::UncertainSource),
            TransferPhase::Copying | TransferPhase::Copied | TransferPhase::Moved => None,
        }
    }

    #[must_use]
    pub fn effects(self) -> (i64, i64, i64) {
        match self {
            Self::AppProtected | Self::LiveHeld => (1, 0, 1),
            Self::MetadataIntentHold | Self::AppleVisibility | Self::ImmichVisibility => (0, 1, 1),
            Self::TrashPending
            | Self::UncertainSource
            | Self::DeletingSource
            | Self::MetadataInFlight => (0, 0, 1),
        }
    }
}
#[derive(Debug)]
pub struct Fence {
    pub kind: FenceKind,
    pub key: AssetKey,
    pub witness: Option<String>,
    pub session: bool,
}
impl Fence {
    #[must_use]
    pub fn new(kind: FenceKind, key: &AssetKey) -> Self {
        Self {
            kind,
            key: key.clone(),
            witness: None,
            session: matches!(
                kind,
                FenceKind::MetadataIntentHold | FenceKind::MetadataInFlight
            ),
        }
    }
}
pub fn witness(asset: &StoredAsset) -> Option<String> {
    use ResourceRole::{Image, LiveVideo, RawImage, Video};
    let key = &asset.key;
    let mut originals = asset.originals();
    let first = originals.next()?;
    let bytes = if let Some(second) = originals.next() {
        if asset.resources.len() != 2
            || asset.is_offline
            || asset.immich_stack != ImmichStackState::Unstacked
        {
            return None;
        }
        let (parent, motion) = match (first.role, second.role) {
            (Image | RawImage, LiveVideo) => (first, second),
            (LiveVideo, Image | RawImage) => (second, first),
            _ => return None,
        };
        if parent.id != key.asset_id
            || motion.id == parent.id
            || parent.name == motion.name
            || motion.id.split('-').map(str::len).ne([8, 4, 4, 4, 12])
            || !motion
                .id
                .bytes()
                .all(|b| b == b'-' || b.is_ascii_hexdigit())
        {
            return None;
        }
        serde_json::to_vec(&(
            key,
            "IMAGE",
            normalize_sha1(parent.sha1.as_deref())?,
            "selectedLiveParent/v1",
            &motion.id,
            "unstacked",
        ))
        .ok()?
    } else {
        let (media, link) = match first.role {
            Image | RawImage => ("IMAGE", "unlinked"),
            Video => ("VIDEO", "forwardNull"),
            _ => return None,
        };
        serde_json::to_vec(&(
            key,
            media,
            normalize_sha1(first.sha1.as_deref())?,
            link,
            "unstacked",
        ))
        .ok()?
    };
    Some(hex(&Sha256::digest(bytes)))
}

/// Originals of a trash operation whose result is not settled.
#[derive(Debug)]
pub struct PendingTrash<'a> {
    pub provider: Provider,
    pub scope: &'a str,
    pub checksums: &'a str,
}
impl PendingTrash<'_> {
    #[must_use]
    pub fn blocks_transfer_of(
        &self,
        asset: &StoredAsset,
        destination: Option<(Provider, &str)>,
    ) -> bool {
        let same_library = asset.key.provider == self.provider && asset.key.scope == self.scope;
        let involved = self.provider == Provider::Apple
            || destination == Some((self.provider, self.scope))
            || same_library;
        involved && {
            let hashes = asset.checksums();
            self.checksums.split(',').any(|hash| hashes.contains(hash))
        }
    }
}
