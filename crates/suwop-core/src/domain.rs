use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

pub use suwop_catalog::model::{
    AppleVisibility, AssetKey, FileSignature, ImmichStackMembership, ImmichStackState,
    LibrarySnapshot, PhotoResource, Presence, Provider, ResourceRole, ScanAccess, StoredAsset,
    TransferIntent, TransferPhase, TransferReceipt, UnifiedPhoto, hex, normalize_sha1,
};
pub use suwop_catalog::unify::catalog;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TransferFile {
    pub resource: PhotoResource,
    pub path: String,
    pub signature: FileSignature,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct TransferBundle {
    pub assets: Vec<StoredAsset>,
    pub files: Vec<TransferFile>,
}
impl TransferBundle {
    #[must_use]
    pub fn signatures(&self) -> BTreeSet<FileSignature> {
        self.files.iter().map(|f| f.signature.clone()).collect()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.assets.is_empty()
            || self.files.is_empty()
            || !self.assets.iter().all(StoredAsset::fingerprints_complete)
            || !self.files.iter().all(|f| {
                f.signature.valid() && normalize_sha1(f.resource.sha1.as_deref()).is_some()
            })
        {
            return Err("すべての原本を読み出せていません。元データは残します。".into());
        }
        let mut expected: Vec<_> = self
            .assets
            .iter()
            .flat_map(StoredAsset::originals)
            .filter_map(|r| normalize_sha1(r.sha1.as_deref()))
            .collect();
        let mut actual: Vec<_> = self
            .files
            .iter()
            .filter_map(|f| normalize_sha1(f.resource.sha1.as_deref()))
            .collect();
        expected.sort();
        actual.sort();
        if expected != actual {
            return Err("原本の構成と転送ファイルが一致しません。".into());
        }
        Ok(())
    }
    pub fn block_duplicates(&mut self) {
        if self.assets.len() > 1 && self.signatures().len() < self.files.len() {
            for a in &mut self.assets {
                a.deletion_blockers
                    .push("同一バイト列の独立した写真が複数あるためコピーのみ".into());
            }
        }
    }
}

pub fn allow_deletion(assets: &[StoredAsset]) -> Result<(), String> {
    if assets.is_empty()
        || !assets.iter().all(|a| {
            a.deletion_blockers.is_empty()
                && a.inventory_complete
                && !a.is_offline
                && a.resources.iter().all(|r| r.role.is_original())
        })
    {
        return Err("安全に移動できない写真です。コピーのみ利用できます。".into());
    }
    Ok(())
}
pub fn verify_source(saved: &TransferReceipt, fresh: &mut TransferBundle) -> Result<(), String> {
    if saved.intent != TransferIntent::Move
        || saved.phase != TransferPhase::Copied
        || !saved.move_blockers().is_empty()
    {
        return Err("この履歴から元データを削除できません。".into());
    }
    fresh.validate()?;
    fresh.block_duplicates();
    allow_deletion(&fresh.assets)?;
    let revisions = |assets: &[StoredAsset]| {
        assets
            .iter()
            .map(|a| {
                (
                    a.key.clone(),
                    (
                        a.revision.clone(),
                        a.latitude.map(f64::to_bits),
                        a.longitude.map(f64::to_bits),
                        a.captured_at.map(f64::to_bits),
                        a.is_favorite,
                    ),
                )
            })
            .collect::<BTreeMap<_, _>>()
    };
    if revisions(&saved.source) != revisions(&fresh.assets)
        || saved.signatures != fresh.signatures()
    {
        return Err("コピー後に転送元が変更されています。元データは残します。".into());
    }
    Ok(())
}
/// Capture instants share an inclusive one-millisecond tolerance throughout
/// upload planning, metadata readback and move verification.
pub(crate) fn same_capture_date(actual: f64, expected: f64) -> bool {
    actual.is_finite() && expected.is_finite() && (actual - expected).abs() <= 0.001
}

pub fn verify_destination(saved: &TransferReceipt, fresh: &TransferBundle) -> Result<(), String> {
    fresh.validate()?;
    let expected: BTreeSet<_> = saved.destination.iter().map(|a| &a.key).collect();
    let actual: BTreeSet<_> = fresh.assets.iter().map(|a| &a.key).collect();
    if expected != actual || !saved.signatures.is_subset(&fresh.signatures()) {
        return Err("転送先の原本を再確認できません。元データは残します。".into());
    }
    // Every source original must retain its own library-level metadata. A
    // merged RAW/JPEG destination cannot represent conflicting source values.
    // Match by original checksum rather than asset order or a shared first asset;
    // the signature check above independently verifies the actual original bytes.
    if saved.intent == TransferIntent::Move {
        if saved.source.is_empty() {
            return Err("転送元がありません。".into());
        }
        for source in &saved.source {
            let preserved: BTreeSet<_> = fresh
                .assets
                .iter()
                .filter(|target| same_transfer_metadata(source, target))
                .flat_map(StoredAsset::checksums)
                .collect();
            if !source.fingerprints_complete() || !source.checksums().is_subset(&preserved) {
                return Err(
                    "転送元すべての撮影日時・位置情報・お気に入りを転送先で保持できません。元データは残します。".into(),
                );
            }
        }
    }
    Ok(())
}

fn same_transfer_metadata(source: &StoredAsset, target: &StoredAsset) -> bool {
    source.is_favorite == target.is_favorite
        && same_location(source, target)
        && match (source.captured_at, target.captured_at) {
            (Some(date), Some(target)) => same_capture_date(date, target),
            (None, None) => true,
            _ => false,
        }
}
#[must_use]
pub fn same_location(a: &StoredAsset, b: &StoredAsset) -> bool {
    let near = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => x.is_finite() && y.is_finite() && (x - y).abs() < 0.000_001,
        (None, None) => true,
        _ => false,
    };
    near(a.latitude, b.latitude) && near(a.longitude, b.longitude)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
// These independent flags mirror PhotoKit facts, not domain state.
#[allow(clippy::struct_excessive_bools)]
pub struct AppleFacts {
    pub asset: StoredAsset,
    pub full_access: bool,
    pub can_delete: bool,
    pub burst: bool,
    pub shared: bool,
    pub live: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<suwop_catalog::metadata::AssetMetadata>,
}
/// What a scan page carries for one photo.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleDescription {
    pub asset: StoredAsset,
    pub metadata: Option<suwop_catalog::metadata::AssetMetadata>,
}
#[must_use]
pub fn describe_apple_page(facts: Vec<AppleFacts>) -> Vec<AppleDescription> {
    facts
        .into_iter()
        .map(|mut facts| AppleDescription {
            metadata: facts
                .metadata
                .take()
                .map(suwop_catalog::metadata::AssetMetadata::paged),
            asset: describe_apple(facts),
        })
        .collect()
}
#[must_use]
pub fn describe_apple(mut facts: AppleFacts) -> StoredAsset {
    let a = &mut facts.asset;
    for resource in &mut a.resources {
        resource.sha1 = normalize_sha1(resource.sha1.as_deref());
    }
    a.deletion_blockers.clear();
    for (blocked, reason) in [
        (!facts.full_access, "写真へのアクセスが制限されています"),
        (!facts.can_delete, "この写真は削除できません"),
        (facts.burst, "バースト写真はコピーのみ"),
        (facts.shared, "共有アルバムの写真はコピーのみ"),
        (facts.live, "Live Photo は関連情報保護のためコピーのみ"),
        (
            a.resources.iter().any(|r| !r.role.is_original()),
            "編集・補助データがあるためコピーのみ",
        ),
    ] {
        if blocked {
            a.deletion_blockers.push(reason.into());
        }
    }
    let complete = a.originals().next().is_some();
    a.inventory_complete = complete;
    facts.asset
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleImportEntry {
    pub file: TransferFile,
    pub kind: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleImportPlan {
    pub entries: Vec<AppleImportEntry>,
    pub metadata: StoredAsset,
}
pub fn apple_import_plan(bundle: &TransferBundle) -> Result<AppleImportPlan, String> {
    bundle.validate()?;
    let mut seen = BTreeSet::new();
    let files: Vec<_> = bundle
        .files
        .iter()
        .filter(|f| seen.insert(f.signature.clone()))
        .collect();
    let image = files
        .iter()
        .filter(|f| f.resource.role == ResourceRole::Image)
        .count();
    let raw = files
        .iter()
        .filter(|f| f.resource.role == ResourceRole::RawImage)
        .count();
    let live = files
        .iter()
        .filter(|f| f.resource.role == ResourceRole::LiveVideo)
        .count();
    let paired = files.len() == 2 && image == 1 && (raw == 1 || live == 1);
    if !(files.len() == 1 && files[0].resource.role != ResourceRole::LiveVideo || paired) {
        return Err(
            "この原本の組み合わせは Apple Photos に追加できません。元データは残します。".into(),
        );
    }
    let entries = files
        .into_iter()
        .map(|f| AppleImportEntry {
            file: f.clone(),
            kind: match f.resource.role {
                ResourceRole::Video => "video",
                ResourceRole::LiveVideo => "pairedVideo",
                ResourceRole::RawImage if paired => "alternatePhoto",
                _ => "photo",
            }
            .into(),
        })
        .collect();
    let mut metadata = bundle.assets[0].clone();
    metadata.is_favorite = bundle.assets.iter().any(|a| a.is_favorite);
    Ok(AppleImportPlan { entries, metadata })
}
