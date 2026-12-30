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

impl AssetMetadata {
    /// A later reading. A field that it could not read keeps what is known.
    #[must_use]
    pub fn refreshed(self, fresh: Self) -> Self {
        let caption_truncated = if fresh.caption.is_some() {
            fresh.caption_truncated
        } else {
            self.caption_truncated
        };
        Self {
            kinds: fresh.kinds,
            is_edited: fresh.is_edited.or(self.is_edited),
            added_at: fresh.added_at.or(self.added_at),
            duration: fresh.duration.or(self.duration),
            width: fresh.width.or(self.width),
            height: fresh.height.or(self.height),
            burst_id: fresh.burst_id.or(self.burst_id),
            represents_burst: fresh.represents_burst.or(self.represents_burst),
            rating: fresh.rating.or(self.rating),
            caption: fresh.caption.or(self.caption),
            caption_truncated,
            keywords: fresh.keywords.or(self.keywords),
            people: fresh.people.or(self.people),
            city: fresh.city.or(self.city),
            state: fresh.state.or(self.state),
            country: fresh.country.or(self.country),
            camera_make: fresh.camera_make.or(self.camera_make),
            camera_model: fresh.camera_model.or(self.camera_model),
            lens: fresh.lens.or(self.lens),
            aperture: fresh.aperture.or(self.aperture),
            exposure_time: fresh.exposure_time.or(self.exposure_time),
            iso: fresh.iso.or(self.iso),
            focal_length: fresh.focal_length.or(self.focal_length),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::MediaKind;

    #[test]
    fn a_reading_replaces_what_it_read_and_keeps_the_rest() {
        let known = AssetMetadata {
            kinds: vec![MediaKind::Bursts],
            caption: Some("長い説明の先頭".into()),
            caption_truncated: Some(true),
            keywords: Some(vec!["海".into()]),
            rating: Some(4),
            city: Some("京都市".into()),
            ..Default::default()
        };
        let unread = known.clone().refreshed(AssetMetadata {
            kinds: known.kinds.clone(),
            ..Default::default()
        });
        assert_eq!(unread, known);
        let read = known.refreshed(AssetMetadata {
            caption: Some(String::new()),
            keywords: Some(vec![]),
            rating: Some(0),
            ..Default::default()
        });
        assert_eq!(read.caption.as_deref(), Some(""));
        assert_eq!(read.caption_truncated, None);
        assert_eq!(read.keywords, Some(vec![]));
        assert_eq!(read.rating, Some(0));
        assert_eq!(read.city.as_deref(), Some("京都市"));
        assert_eq!(read.kinds, [] as [MediaKind; 0]);
    }
}
