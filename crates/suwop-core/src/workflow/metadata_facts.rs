//! Keeps what people see and search in step with the edits they made.
use super::{MetadataWitness, Runtime};
use crate::{
    domain::Provider,
    journal_store::failure,
    metadata::{AssetMetadata, MetadataEdit, MetadataRecord},
};
use suwop_catalog::{StoreError, WriteTx};

impl Runtime<'_> {
    pub(super) fn save_verified_metadata(
        &mut self,
        record: &MetadataRecord,
        after: Vec<MetadataWitness>,
    ) -> Result<(), String> {
        let mut assets: Vec<_> = after.iter().map(|w| w.asset.clone()).collect();
        self.preserve_original_fingerprints(&mut assets);
        self.revisions
            .save_with(&self.catalog, record, &assets, |tx| {
                after
                    .into_iter()
                    .try_for_each(|witness| show(tx, &record.edit, witness))
            })
            .map_err(|error| failure(&self.access, error))
    }

    /// Someone who never saw the present text cannot have meant to replace it.
    pub(super) fn admit_seen_caption(
        &self,
        before: &[MetadataWitness],
        edit: &MetadataEdit,
    ) -> Result<(), String> {
        for witness in before {
            let present = match (witness.asset.key.provider, edit) {
                (Provider::Apple, MetadataEdit::Caption { .. }) => witness
                    .values
                    .caption
                    .as_deref()
                    .ok_or("現在のキャプションを読み取れないため変更できません。")?,
                (Provider::Immich, MetadataEdit::Description { .. }) => &witness.values.description,
                _ => return Ok(()),
            };
            let shown = self
                .catalog
                .read(|tx| tx.metadata(&witness.asset.key))
                .map_err(|_| crate::journal_store::ERROR)?
                .and_then(|known| known.caption)
                .unwrap_or_default();
            if !present.trim().is_empty() && present.trim() != shown.trim() {
                return Err(
                    "表示中の内容と保存先の説明が異なります。一覧を更新してから編集してください。"
                        .into(),
                );
            }
        }
        Ok(())
    }
}

fn show(
    tx: &mut WriteTx<'_>,
    edit: &MetadataEdit,
    witness: MetadataWitness,
) -> Result<(), StoreError> {
    let MetadataWitness {
        asset,
        values,
        metadata,
    } = witness;
    if asset.key.provider == Provider::Apple {
        if matches!(edit, MetadataEdit::Description { .. }) {
            let text = Some(values.description.as_str()).filter(|text| !text.is_empty());
            tx.set_description(&asset.key, text)?;
        }
        return metadata.map_or(Ok(()), |fresh| {
            tx.update_metadata(&asset.key, |known| known.refreshed(fresh))
        });
    }
    tx.update_metadata(&asset.key, |known| {
        let kinds = known.kinds.clone();
        known.refreshed(AssetMetadata {
            kinds,
            caption: Some(values.description),
            rating: values.rating,
            keywords: values.keywords,
            ..AssetMetadata::default()
        })
    })
}
