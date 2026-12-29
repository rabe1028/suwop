use super::{
    AssetKey, BrowserOptions, Grouping, PhotoTile, ReadTx, Result, SessionSnapshot, StoreError,
    albums, bounded, gallery,
};
use crate::search::{self, Phrase};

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

pub(super) fn phrases(
    tx: &ReadTx<'_>,
    session: &SessionSnapshot,
    spec: &BrowserOptions,
) -> Result<Vec<Phrase>> {
    let mut phrases = search::interpret(&spec.query, spec.reference_day.and_then(search::day));
    if phrases.len() > search::MOST_PHRASES {
        return Err(StoreError::Invalid);
    }
    if phrases.iter().all(|phrase| phrase.album_words().is_none()) {
        return Ok(phrases);
    }
    let readable = albums::access(tx, session)?.readable;
    let titles: Vec<_> = tx
        .album_titles(session.apple_ok, readable)?
        .into_iter()
        .map(|(id, title)| (id, search::same_kana(&title)))
        .collect();
    for phrase in &mut phrases {
        if let Some(words) = phrase.album_words() {
            let named = titles.iter().filter(|(_, title)| title.contains(words));
            phrase.include_albums(named.map(|(id, _)| *id).collect());
        }
    }
    Ok(phrases)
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
