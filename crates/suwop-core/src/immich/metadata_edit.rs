use super::{Asset, Session, keywords::Tag};
use crate::{app::Context, metadata::MetadataValues};
use serde_json::{Value, json};

pub(crate) struct MetadataReading {
    pub asset: Asset,
    /// Everything but the date and place, which belong to the asset record.
    pub values: MetadataValues,
    pub tags: Option<Vec<Tag>>,
}

impl Session {
    pub(crate) async fn metadata_observation(
        &self,
        ctx: &Context,
        id: &str,
    ) -> Result<MetadataReading, String> {
        super::valid_id(id)?;
        let value: Value = self.json(ctx, &format!("assets/{id}"), "GET", None).await?;
        let asset: Asset =
            serde_json::from_value(value.clone()).map_err(|_| "メタデータを読み取れません。")?;
        if asset.id != id
            || asset.owner_id != self.user_id
            || asset.is_trashed
            || asset.visibility.as_deref() == Some("locked")
        {
            return Err("写真の所有者または状態が変わりました。".into());
        }
        let description = value
            .get("exifInfo")
            .and_then(|exif| exif.get("description"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let zone = asset
            .exif_info
            .as_ref()
            .and_then(|exif| exif.time_zone.clone());
        let tags = tags(&value)?;
        Ok(MetadataReading {
            values: MetadataValues {
                time_zone: zone,
                description,
                rating: rating(&value),
                keywords: tags.as_deref().map(words),
                ..Default::default()
            },
            asset,
            tags,
        })
    }
    pub(crate) async fn write_description(
        &self,
        ctx: &Context,
        id: &str,
        text: &str,
    ) -> Result<(), String> {
        // The caller durably records SubmittedUnknown before this single-member write.
        super::valid_id(id)?;
        let _: Value = self
            .json(
                ctx,
                &format!("assets/{id}"),
                "PUT",
                Some(json!({"description":text})),
            )
            .await?;
        Ok(())
    }
}

/// Absent without EXIF, and for a value outside 1 to 5 such as "rejected".
fn rating(asset: &Value) -> Option<u8> {
    match asset.get("exifInfo")?.get("rating")? {
        Value::Null => Some(0),
        value => value.as_f64().and_then(|stars| {
            (0_u8..=5).find(|star| (f64::from(*star) - stars).abs() < f64::EPSILON)
        }),
    }
}

fn tags(asset: &Value) -> Result<Option<Vec<Tag>>, String> {
    asset
        .get("tags")
        .filter(|tags| !tags.is_null())
        .map(|tags| serde_json::from_value(tags.clone()))
        .transpose()
        .map_err(|_| "Immich のタグを読み取れません。".into())
}

fn words(tags: &[Tag]) -> Vec<String> {
    let mut words: Vec<_> = tags.iter().map(|tag| tag.value.clone()).collect();
    words.sort_unstable();
    words
}

#[cfg(test)]
mod tests {
    use super::{rating, tags, words};
    use crate::metadata::{MetadataEdit, MetadataValues};
    use serde_json::json;

    #[test]
    fn a_missing_value_is_not_an_empty_one() -> Result<(), String> {
        let missing = json!({"exifInfo": {}});
        assert_eq!(rating(&missing), None);
        assert_eq!(tags(&missing)?, None);
        let empty = json!({"exifInfo": {"rating": null}, "tags": []});
        assert_eq!(rating(&empty), Some(0));
        assert_eq!(tags(&empty)?.as_deref().map(words), Some(vec![]));
        assert_eq!(rating(&json!({"exifInfo": {"rating": 4}})), Some(4));
        assert_eq!(rating(&json!({"exifInfo": {"rating": -1}})), None);
        assert!(tags(&json!({"tags": [{"id": 1}]})).is_err());
        Ok(())
    }

    fn before() -> MetadataValues {
        MetadataValues {
            captured_at: Some(1_730_615_400.125),
            time_zone: Some("UTC-5".into()),
            latitude: None,
            longitude: None,
            description: "preserved".into(),
            ..Default::default()
        }
    }
    #[test]
    fn capture_date_undo_cannot_invent_missing_timezone() {
        let edit = MetadataEdit::CapturedAt {
            local: "2024-01-01T12:00:00".into(),
            zone: "UTC".into(),
            occurrence: None,
        };
        let mut original = before();
        assert!(edit.restoring(&original).is_ok());
        original.time_zone = None;
        assert!(edit.restoring(&original).is_err());
        assert!(original.time_zone.is_none());
    }
}
