//! Native callback-owned readback. It is never a renewed write/read grant.
use super::{MetadataWitness, Runtime, same_originals, settle, witness};
use crate::{
    app::{ShellOperation, io},
    domain::{AppleDescription, AssetKey, Provider},
    metadata::{AppleMetadataMember, MetadataEdit, MetadataOutcome, MetadataValues},
};

const APPLE_METADATA_LIMIT: usize = 500;

impl Runtime<'_> {
    pub(super) fn apple_metadata_witnesses(
        &self,
        keys: &[AssetKey],
        observed: Vec<AppleDescription>,
    ) -> Result<Vec<MetadataWitness>, String> {
        if observed.len() != keys.len() {
            return Err("保存先の全項目を確認できません。".into());
        }
        let mut result: Vec<MetadataWitness> = Vec::new();
        for AppleDescription { asset, metadata } in observed {
            if !keys.contains(&asset.key) || result.iter().any(|w| w.asset.key == asset.key) {
                return Err("異なる項目が返りました。".into());
            }
            let previous = self
                .records
                .metadata_operations
                .iter()
                .rev()
                .filter(|record| record.outcome == MetadataOutcome::VerifiedApplied)
                .flat_map(|record| &record.after)
                .find(|w| w.asset.key == asset.key);
            let description = previous.map_or_else(String::new, |w| w.values.description.clone());
            let zone = previous.and_then(|w| w.values.time_zone.clone());
            let mut keywords = metadata.as_ref().and_then(|m| m.keywords.clone());
            if let Some(words) = &mut keywords {
                words.sort_unstable();
            }
            let values = MetadataValues {
                time_zone: zone,
                description,
                caption: metadata.as_ref().and_then(|m| m.caption.clone()),
                rating: metadata.as_ref().and_then(|m| m.rating),
                keywords,
                ..Default::default()
            };
            result.push(witness(asset, values, metadata));
        }
        Ok(result)
    }

    pub(super) async fn apply_apple_metadata_batch(
        &self,
        keys: &[AssetKey],
        edits: &[MetadataEdit],
        before: Vec<MetadataWitness>,
        submitted: &mut bool,
    ) -> Result<Vec<MetadataWitness>, String> {
        self.check_keys(keys)?;
        let fresh = self.metadata_witnesses(keys).await?;
        super::same_witnesses(&before, &fresh)?;
        let members = keys
            .iter()
            .zip(edits)
            .map(|(key, edit)| {
                let original = before
                    .iter()
                    .find(|w| w.asset.key == *key)
                    .ok_or("変更前の項目がありません。")?;
                Ok(AppleMetadataMember {
                    before: original.asset.clone(),
                    change: edit.change()?.ok_or("ネイティブ変更内容がありません。")?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut result = Vec::with_capacity(keys.len());
        for ((keys, edits), members) in keys
            .chunks(APPLE_METADATA_LIMIT)
            .zip(edits.chunks(APPLE_METADATA_LIMIT))
            .zip(members.chunks(APPLE_METADATA_LIMIT))
        {
            self.check_content_generation(keys)?;
            *submitted = true;
            let assets: Vec<AppleDescription> = io(
                self.ctx,
                ShellOperation::AppleMetadataBatchVerified {
                    members: members.to_vec(),
                },
            )
            .await?;
            let observed = self.apple_metadata_witnesses(keys, assets)?;
            for (key, edit) in keys.iter().zip(edits) {
                let prior = before
                    .iter()
                    .find(|w| w.asset.key == *key)
                    .ok_or("変更前の項目がありません。")?;
                let current = observed
                    .iter()
                    .find(|w| w.asset.key == *key)
                    .ok_or("変更後の項目がありません。")?;
                same_originals(&prior.asset, &current.asset, edit)?;
                settle::unchanged_fields(&prior.values, &current.values, edit, Provider::Apple)?;
            }
            result.extend(observed);
        }
        Ok(result)
    }
}
