//! Keeps what people see and search in step with the edits they made.
use super::{MetadataWitness, Runtime};
use crate::{
    domain::{AssetKey, Provider},
    journal_store::failure,
    metadata::{AssetMetadata, MetadataEdit, MetadataRecord},
};
use suwop_repository::{StoreError, WriteTx};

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
                for witness in after {
                    if witness.asset.key.provider == Provider::Apple
                        && matches!(record.edit, MetadataEdit::Description { .. })
                    {
                        let text = Some(witness.values.description.as_str());
                        tx.set_description(
                            &witness.asset.key,
                            text.filter(|text| !text.is_empty()),
                        )?;
                    }
                    show(tx, witness)?;
                }
                Ok(())
            })
            .map_err(|error| failure(&self.access, error))
    }

    pub(in crate::workflow) async fn read_metadata(
        &mut self,
        keys: &[AssetKey],
    ) -> Result<String, String> {
        let provider = self.check_keys(keys)?;
        if provider == Provider::Amazon {
            return Err("この保存先の情報は読み込めません。".into());
        }
        self.ensure_connections([provider]).await?;
        let observed = self.metadata_witnesses(keys).await?;
        self.check_keys(keys)?;
        self.catalog
            .write(|tx| {
                observed
                    .into_iter()
                    .try_for_each(|witness| show(tx, witness))
            })
            .map_err(|error| failure(&self.access, error))?;
        Ok("保存先の情報を読み込みました。".into())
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
                    "表示中の説明と保存先の説明が違います。保存先の説明を読み込み、全文を確認してから編集してください。"
                        .into(),
                );
            }
        }
        Ok(())
    }
}

fn show(tx: &mut WriteTx<'_>, witness: MetadataWitness) -> Result<(), StoreError> {
    let MetadataWitness {
        asset,
        values,
        metadata,
    } = witness;
    if asset.key.provider == Provider::Apple {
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
