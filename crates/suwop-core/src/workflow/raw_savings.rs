//! One explicitly selected Apple asset. Creation and deletion have separate
//! durable, single-use phases. A lost reply never grants a new write permit.
use super::{AssetKey, Provider, Runtime, ShellOperation, TransferIntent, io};
use crate::{
    browser::GalleryDestinationKey as Target,
    domain::{
        AppleFacts, FileSignature, ResourceRole, StoredAsset, TransferBundle, TransferFile,
        describe_apple,
    },
};
use serde::{Deserialize, Serialize};
use suwop_catalog::{StoreError, model::ImmichVisibility, stage::RowRev};

const STALE: &str = "原本・表示状態・メタデータを確認できません。元のペアは削除しません。";
const ALBUM: &str =
    "編集できないアルバム、または所属・並び順の変更があります。元のペアは削除しません。";
const STACK: &str = "Immich で同じ JPEG と RAW だけのスタックを確認できません。";
const UNKNOWN: &str =
    "前回の写真変更の結果が不明です。自動で再実行しません。写真アプリで確認してください。";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
struct Album {
    id: String,
    editable: bool,
    smart: bool,
    source: Option<u64>,
    replacement: Option<u64>,
    order: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct Inspection {
    source: AppleFacts,
    replacement: Option<AppleFacts>,
    jpeg: bool,
    albums: Vec<Album>,
}

fn require(ok: bool, reason: &str) -> Result<(), String> {
    if ok { Ok(()) } else { Err(reason.into()) }
}

fn safe_asset(facts: &AppleFacts) -> Result<&StoredAsset, String> {
    let asset = &facts.asset;
    require(
        asset.key.provider == Provider::Apple
            && !asset.key.asset_id.is_empty()
            && !asset.revision.is_empty()
            && asset.content_visible()
            && !asset.is_offline
            && asset.inventory_complete
            && asset.deletion_blockers.is_empty()
            && describe_apple(facts.clone()).deletion_blockers.is_empty(),
        STALE,
    )?;
    Ok(asset)
}

fn same_metadata(a: &StoredAsset, b: &StoredAsset) -> bool {
    a.captured_at == b.captured_at
        && a.latitude == b.latitude
        && a.longitude == b.longitude
        && a.is_favorite == b.is_favorite
}

impl Inspection {
    fn validate(&self) -> Result<(), String> {
        let old = safe_asset(&self.source)?;
        require(
            self.jpeg
                && old.resources.len() == 2
                && [ResourceRole::Image, ResourceRole::RawImage]
                    .iter()
                    .all(|role| old.resources.iter().any(|r| r.role == *role)),
            STALE,
        )?;
        if let Some(facts) = &self.replacement {
            let new = safe_asset(facts)?;
            require(
                new.key != old.key
                    && new.key.scope == old.key.scope
                    && same_metadata(old, new)
                    && matches!(new.resources.as_slice(), [r] if r.role==ResourceRole::Image),
                STALE,
            )?;
        }
        for album in &self.albums {
            let index = album.source.ok_or(ALBUM)?;
            require(
                album.editable
                    && !album.smart
                    && !album.id.is_empty()
                    && album.order.len() == 64
                    && if self.replacement.is_some() {
                        album.replacement.is_some() && album.replacement == index.checked_add(1)
                    } else {
                        album.replacement.is_none()
                    },
                ALBUM,
            )?;
        }
        Ok(())
    }

    fn follows(&self, before: &Self) -> Result<(), String> {
        self.validate()?;
        before.validate()?;
        require(self.source.asset == before.source.asset, STALE)?;
        require(
            self.albums.len() == before.albums.len()
                && self
                    .albums
                    .iter()
                    .zip(&before.albums)
                    .all(|(a, b)| a.id == b.id && a.source == b.source && a.order == b.order),
            ALBUM,
        )
    }
}

/// Called from inside `PhotoKit`'s changes block before issuing any request.
pub fn validate_submission(input: &str) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Check {
        expected: Inspection,
        fresh: Inspection,
    }
    let Check { expected, fresh } = serde_json::from_str(input).map_err(|_| STALE)?;
    fresh.follows(&expected)?;
    require(
        fresh.replacement.map(|a| a.asset) == expected.replacement.map(|a| a.asset),
        STALE,
    )
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
enum Phase {
    NotCreated,
    Creating,
    Created,
    Deleting,
    Archived,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Receipt {
    intent: TransferIntent,
    phase: Phase,
    original: Inspection,
    jpeg_name: String,
    replacement: Option<AssetKey>,
    destination: Target,
    remote: Vec<AssetKey>,
    jpeg: FileSignature,
    raw: FileSignature,
}

fn file(bundle: &TransferBundle, role: ResourceRole) -> Result<&TransferFile, String> {
    let mut matches = bundle.files.iter().filter(|f| f.resource.role == role);
    let item = matches.next().ok_or(STALE)?;
    require(
        matches.next().is_none()
            && bundle
                .assets
                .iter()
                .flat_map(StoredAsset::originals)
                .any(|r| r.role == role && r.sha1 == item.resource.sha1),
        STALE,
    )?;
    Ok(item)
}

fn verify_stack(
    remote: &TransferBundle,
    jpeg: &FileSignature,
    raw: &FileSignature,
) -> Result<(), String> {
    remote.validate()?;
    let [a, b] = remote.assets.as_slice() else {
        return Err(STACK.into());
    };
    require(
        super::raw_stack::paired(a, b)
            && remote.files.len() == 2
            && jpeg != raw
            && remote.assets.iter().all(|a| {
                a.key.provider == Provider::Immich
                    && a.immich_visibility == Some(ImmichVisibility::Timeline)
                    && a.immich_stack == crate::domain::ImmichStackState::Stacked
                    && a.resources.len() == 1
            })
            && file(remote, ResourceRole::Image)?.signature == *jpeg
            && file(remote, ResourceRole::RawImage)?.signature == *raw,
        STACK,
    )
}

fn verify_apple(bundle: &TransferBundle, expected: &StoredAsset) -> Result<(), String> {
    bundle.validate()?;
    require(
        matches!(bundle.assets.as_slice(), [a] if a.key == expected.key && a.revision==expected.revision
        && a.content_visible() && a.deletion_blockers.is_empty() && same_metadata(a,expected)
        && a.resources.len()==expected.resources.len() &&
        a.resources.iter().zip(&expected.resources).all(|(x,y)| x.role==y.role && x.name==y.name && x.id==y.id && file(bundle,x.role).is_ok())),
        STALE,
    )
}

mod run;
pub(crate) use run::{held, notice};
#[cfg(test)]
mod tests;
