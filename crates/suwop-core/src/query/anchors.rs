#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CollectionPage {
    pub scope: GalleryDestinationKey,
    pub parent: Option<String>,
    pub after: Option<i64>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct CollectionRow {
    pub ordinal: i64,
    pub collection: crate::albums::StoredCollection,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AlbumMembers {
    pub photo_id: Option<i64>,
    pub key: AlbumKey,
    pub after: Option<i64>,
    pub limit: u32,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AlbumMemberKey {
    pub ordinal: i64,
    pub key: AssetKey,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ViewerAnchor {
    pub key: AssetKey,
    pub spec: BrowserOptions,
    pub grouping: Grouping,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AnchorReply {
    pub seq: u64,
    pub cursor: Option<Cursor>,
    pub position: Option<PhotoPosition>,
}
use super::{
    AlbumKey, AssetKey, BrowserOptions, Cursor, GalleryDestinationKey, Grouping, PhotoPosition,
    Provider, ReadTx, Result, SessionSnapshot, bounded, gallery,
};

impl CollectionPage {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<CollectionRow>> {
        bounded(self.limit, 200)?;
        if self.scope.provider == Provider::Apple && !s.apple_ok {
            return Ok(vec![]);
        }
        Ok(tx
            .collection_level(
                self.scope.provider,
                &self.scope.scope,
                self.parent.as_deref(),
                self.after,
                self.limit,
            )?
            .into_iter()
            .map(|(ordinal, collection)| CollectionRow {
                ordinal,
                collection,
            })
            .collect())
    }
}
impl AlbumMembers {
    pub fn read(
        &self,
        tx: &ReadTx<'_>,
        s: &SessionSnapshot,
        _seq: u64,
    ) -> Result<Vec<AlbumMemberKey>> {
        bounded(self.limit, 512)?;
        let k = &self.key;
        let Some(row) = tx
            .albums_page(
                s.apple_ok,
                super::albums::access(tx, s)?,
                (0, 0),
                1,
                Some((k.provider, &k.scope, &k.album_id)),
                None,
            )?
            .pop()
            .filter(|r| r.readable)
        else {
            return Ok(vec![]);
        };
        Ok(tx
            .visible_album_members(row.id, self.after, self.limit, self.photo_id)?
            .into_iter()
            .map(|(ordinal, asset_id)| AlbumMemberKey {
                ordinal,
                key: AssetKey {
                    provider: k.provider,
                    scope: k.scope.clone(),
                    asset_id,
                },
            })
            .collect())
    }
}
impl ViewerAnchor {
    pub fn read(&self, tx: &ReadTx<'_>, s: &SessionSnapshot, seq: u64) -> Result<AnchorReply> {
        let mut answer = AnchorReply {
            seq,
            cursor: None,
            position: None,
        };
        let Some((id, pk)) = tx.visible_identity(&self.key, s.apple_ok)? else {
            return Ok(answer);
        };
        let b = gallery::browse(tx, s, &self.spec, self.grouping)?;
        if let Some((seek, index)) = b.timeline_position(id)? {
            answer.cursor = Some(seek.into());
            answer.position = Some(PhotoPosition {
                seq,
                section: None,
                index,
            });
            return Ok(answer);
        }
        let mut previous = None;
        let mut index = 0;
        b.visit(None, true, |day, seek| {
            let section = self.grouping.key(day);
            if previous != section {
                index = 0;
            }
            previous = section;
            if seek.id == id
                && (!matches!(
                    self.spec.source,
                    Some(super::WindowSource::AlbumCandidates(_))
                ) || seek.ordinal == Some(pk))
            {
                answer.cursor = Some(seek.into());
                answer.position = Some(PhotoPosition {
                    seq,
                    section,
                    index,
                });
                return false;
            }
            index += 1;
            true
        })?;
        Ok(answer)
    }
}
