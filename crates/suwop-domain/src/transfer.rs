use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::model::{
    FileSignature, PhotoResource, StoredAsset, TransferIntent, TransferPhase, TransferReceipt,
    normalize_sha1,
};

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
#[must_use]
pub fn same_capture_date(actual: f64, expected: f64) -> bool {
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
