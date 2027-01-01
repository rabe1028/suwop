//! Read-only RAW+JPEG preflight. An identical JPEG can reacquire the
//! other resource through iCloud, even after an initial JPEG-only read.
use super::{AssetKey, Provider, Runtime, ShellOperation, io};
use crate::{
    browser::GalleryDestinationKey as Target,
    domain::{
        AppleFacts, FileSignature, ResourceRole, StoredAsset, TransferBundle, TransferFile,
        describe_apple,
    },
};
use serde::Deserialize;
use suwop_repository::{StoreError, model::ImmichVisibility};

const STALE: &str =
    "未編集の RAW＋JPEG と写真へのフルアクセスが必要です。原本や表示状態も確認してください。";
const ALBUM: &str =
    "編集できない通常アルバム、共有アルバム、または所属の変更を検出しました。診断を中止しました。";
const STACK: &str = "Immich で同じ JPEG と RAW だけのスタックを確認できません。";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Album {
    id: String,
    editable: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Inspection {
    source: AppleFacts,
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
        require(
            self.albums.iter().all(|a| a.editable && !a.id.is_empty())
                && self.albums.windows(2).all(|pair| pair[0].id < pair[1].id),
            ALBUM,
        )
    }

    fn follows(&self, before: &Self) -> Result<(), String> {
        self.validate()?;
        require(self.source.asset == before.source.asset, STALE)?;
        require(self.albums == before.albums, ALBUM)
    }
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
#[cfg(test)]
mod tests;
