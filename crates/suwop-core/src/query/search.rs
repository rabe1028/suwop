use super::{
    AssetKey, BrowserOptions, Grouping, PhotoTile, ReadTx, Result, SessionSnapshot, bounded,
    gallery,
};
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SemanticHits {
    pub model_key: String,
    pub vector: Vec<f32>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SemanticHit {
    pub asset: AssetKey,
    pub distance: f32,
    pub tile: PhotoTile,
}
impl SemanticHits {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<SemanticHit>> {
        bounded(self.limit, 100)?;
        let b = gallery::browse(tx, s, &BrowserOptions::default(), Grouping::All)?;
        let mut hits = vec![];
        for (asset, distance, id) in
            tx.semantic(&self.model_key, &self.vector, self.limit, s.apple_ok)?
        {
            if let Some(t) = b.tiles(&[id])?.pop() {
                hits.push(SemanticHit {
                    asset,
                    distance,
                    tile: t.into(),
                });
            }
        }
        Ok(hits)
    }
}
