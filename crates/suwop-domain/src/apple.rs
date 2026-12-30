use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    metadata::AssetMetadata,
    model::{ResourceRole, StoredAsset, normalize_sha1},
    transfer::{TransferBundle, TransferFile},
};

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
    pub metadata: Option<AssetMetadata>,
}
/// What a scan page carries for one photo.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleDescription {
    pub asset: StoredAsset,
    pub metadata: Option<AssetMetadata>,
}
#[must_use]
pub fn describe_apple_page(facts: Vec<AppleFacts>) -> Vec<AppleDescription> {
    facts
        .into_iter()
        .map(|mut facts| AppleDescription {
            metadata: facts.metadata.take().map(AssetMetadata::paged),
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
