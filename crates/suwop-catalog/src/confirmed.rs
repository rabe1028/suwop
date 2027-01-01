//! Facts that a verified edit confirmed, stored together with the record of that edit.
use crate::{
    ReadTx, Result, WriteTx,
    metadata::{AssetMetadata, AssetMetadataEntry},
    model::AssetKey,
};
use rusqlite::{OptionalExtension, params};

impl ReadTx<'_> {
    pub fn metadata(&self, key: &AssetKey) -> Result<Option<AssetMetadata>> {
        let body: Option<String> = self
            .db
            .prepare_cached(
                "SELECT m.body FROM scope s JOIN asset a ON a.scope_id=s.id
                 JOIN asset_metadata m ON m.asset_pk=a.pk
                 WHERE s.provider=? AND s.name=? AND a.native_id=?",
            )?
            .query_row(
                params![key.provider as i64, key.scope, key.asset_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(body.map(|body| serde_json::from_str(&body)).transpose()?)
    }
}

impl WriteTx<'_> {
    pub fn update_metadata(
        &mut self,
        key: &AssetKey,
        change: impl FnOnce(AssetMetadata) -> AssetMetadata,
    ) -> Result<()> {
        let known = self.read().metadata(key)?.unwrap_or_default();
        self.put_metadata(&[AssetMetadataEntry {
            key: key.clone(),
            metadata: change(known),
        }])
    }
}
