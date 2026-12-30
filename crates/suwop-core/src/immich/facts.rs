//! Reads the display facts of an asset response. They stay out of `Asset`, which is compared
//! as a whole after an upload, and a field that cannot be read never fails a listing.
use crate::metadata::{AssetMetadata, AssetPerson, MediaKind};
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) type ListedFacts = BTreeMap<String, AssetMetadata>;

pub(super) fn collect(items: &[Value], facts: &mut ListedFacts) {
    for item in items {
        if let Some(id) = item["id"].as_str() {
            facts.insert(id.into(), metadata(item));
        }
    }
}

fn metadata(asset: &Value) -> AssetMetadata {
    let exif = &asset["exifInfo"];
    let exif_text = |name: &str| exif[name].as_str().map(str::to_owned);
    let (width, height) = size(asset, exif);
    AssetMetadata {
        kinds: kinds(asset, exif),
        is_edited: asset["isEdited"].as_bool(),
        added_at: asset["createdAt"].as_str().and_then(instant),
        duration: duration(&asset["duration"]),
        width,
        height,
        rating: exif.is_object().then(|| stars(&exif["rating"])),
        caption: exif
            .is_object()
            .then(|| exif_text("description").unwrap_or_default()),
        keywords: keywords(asset),
        people: asset["people"].as_array().map(|people| shown(people)),
        city: exif_text("city"),
        state: exif_text("state"),
        country: exif_text("country"),
        camera_make: exif_text("make"),
        camera_model: exif_text("model"),
        lens: exif_text("lensModel"),
        aperture: exif["fNumber"].as_f64(),
        exposure_time: exif["exposureTime"].as_str().and_then(exposure),
        iso: whole(&exif["iso"]),
        focal_length: exif["focalLength"].as_f64(),
        ..AssetMetadata::default()
    }
    .normalized()
}

fn kinds(asset: &Value, exif: &Value) -> Vec<MediaKind> {
    let mut kinds = vec![];
    if exif["projectionType"].as_str() == Some("EQUIRECTANGULAR") {
        kinds.push(MediaKind::Panoramas);
    }
    if matches!(
        asset["originalMimeType"].as_str(),
        Some("image/gif" | "image/apng")
    ) {
        kinds.push(MediaKind::Animated);
    }
    kinds
}

/// Older servers only report the stored size, which a rotated photo swaps on screen.
fn size(asset: &Value, exif: &Value) -> (Option<u32>, Option<u32>) {
    if let (Some(width), Some(height)) = (whole(&asset["width"]), whole(&asset["height"])) {
        return (Some(width), Some(height));
    }
    let stored = (
        whole(&exif["exifImageWidth"]),
        whole(&exif["exifImageHeight"]),
    );
    if matches!(exif["orientation"].as_str(), Some("5" | "6" | "7" | "8")) {
        (stored.1, stored.0)
    } else {
        stored
    }
}

fn whole(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|number| u32::try_from(number).ok())
}

fn instant(text: &str) -> Option<f64> {
    let date = chrono::DateTime::parse_from_rfc3339(text).ok()?;
    #[allow(clippy::cast_precision_loss)]
    Some(date.timestamp_millis() as f64 / 1000.)
}

/// Milliseconds, or `0:00:12.345` from a server before version 3.
fn duration(value: &Value) -> Option<f64> {
    if let Some(milliseconds) = value.as_f64() {
        return Some(milliseconds / 1000.);
    }
    value
        .as_str()?
        .split(':')
        .try_fold(0., |all, part| Some(all * 60. + part.parse::<f64>().ok()?))
}

/// `1/125` or a number of seconds.
fn exposure(text: &str) -> Option<f64> {
    match text.split_once('/') {
        Some((part, whole)) => {
            Some(part.trim().parse::<f64>().ok()? / whole.trim().parse::<f64>().ok()?)
        }
        None => text.trim().parse().ok(),
    }
}

/// A rejected photo has a negative rating and no stars.
fn stars(rating: &Value) -> u8 {
    rating
        .as_f64()
        .and_then(|rating| (1..=5).find(|stars| (f64::from(*stars) - rating).abs() < 0.5))
        .unwrap_or(0)
}

/// The whole path of a tag keeps `旅行/海` apart from `絵/海`.
pub(super) fn keywords(asset: &Value) -> Option<Vec<String>> {
    let tags = asset["tags"].as_array()?.iter();
    Some(
        tags.filter_map(|tag| tag["value"].as_str().or_else(|| tag["name"].as_str()))
            .map(str::to_owned)
            .collect(),
    )
}

fn shown(people: &[Value]) -> Vec<AssetPerson> {
    people
        .iter()
        .filter(|person| person["isHidden"].as_bool() == Some(false))
        .filter_map(|person| {
            Some(AssetPerson {
                id: person["id"].as_str()?.into(),
                name: person["name"].as_str().unwrap_or_default().into(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_full_response_becomes_facts() {
        let facts = metadata(&json!({
            "createdAt":"2025-07-01T00:00:01.500Z", "duration":12_345, "width":4032, "height":3024,
            "isEdited":true, "originalMimeType":"image/gif",
            "exifInfo":{"city":"札幌市","state":"北海道","country":"日本","description":"",
                "exposureTime":"1/125","fNumber":1.8,"focalLength":6.9,"iso":100,"make":"Apple",
                "model":"iPhone","lensModel":"Main","rating":4,"projectionType":"EQUIRECTANGULAR"},
            "people":[{"id":"p","name":"花子","isHidden":false},
                {"id":"secret","name":"隠した人","isHidden":true},
                {"id":"undecided","name":""},
                {"id":"unnamed","name":"","isHidden":false}],
            "tags":[{"id":"t","name":"海","value":"旅行/海"}]
        }));
        assert_eq!(facts.added_at, Some(1_751_328_001.5));
        assert_eq!(facts.duration, Some(12.345));
        assert_eq!((facts.width, facts.height), (Some(4032), Some(3024)));
        assert_eq!(facts.kinds, [MediaKind::Panoramas, MediaKind::Animated]);
        assert_eq!((facts.is_edited, facts.rating), (Some(true), Some(4)));
        assert_eq!(facts.caption.as_deref(), Some(""));
        assert_eq!(facts.exposure_time, Some(0.008));
        assert_eq!((facts.iso, facts.aperture), (Some(100), Some(1.8)));
        assert_eq!(facts.keywords, Some(vec!["旅行/海".into()]));
        let people = facts.people.unwrap_or_default().into_iter();
        let people = people.map(|person| (person.id, person.name));
        let expected = [("p", "花子"), ("unnamed", "")];
        assert!(people.eq(expected.map(|(id, name)| (id.into(), name.into()))));
    }

    #[test]
    fn a_missing_field_is_unknown_and_an_unset_one_is_empty() {
        let bare = metadata(&json!({"id":"a"}));
        assert_eq!(bare, AssetMetadata::default());
        let unset = metadata(&json!({
            "duration":null, "width":null, "tags":[], "people":[],
            "exifInfo":{"rating":null,"description":null,"city":null}
        }));
        assert_eq!(
            (unset.rating, unset.caption.as_deref()),
            (Some(0), Some(""))
        );
        assert_eq!((unset.keywords, unset.people), (Some(vec![]), Some(vec![])));
        assert_eq!((unset.city, unset.duration), (None, None));
    }

    #[test]
    fn unreadable_fields_do_not_spoil_the_others() {
        let odd = metadata(&json!({
            "createdAt":"yesterday", "duration":{"value":1}, "width":-5, "isEdited":"yes",
            "tags":[3,{"name":"空"}], "people":[{"id":7,"isHidden":false},{"id":"p","name":"x"}],
            "exifInfo":{"iso":"high","rating":-1,"exposureTime":"1/0","fNumber":null,"make":"Sony"}
        }));
        assert_eq!((odd.added_at, odd.duration, odd.width), (None, None, None));
        assert_eq!(
            (odd.iso, odd.exposure_time, odd.rating),
            (None, None, Some(0))
        );
        assert_eq!(odd.keywords, Some(vec!["空".into()]));
        assert_eq!(odd.people, Some(vec![]));
        assert_eq!(odd.camera_make.as_deref(), Some("Sony"));
        let legacy = metadata(&json!({"duration":"0:01:02.500",
            "exifInfo":{"exifImageWidth":4000,"exifImageHeight":3000,"orientation":"6"}}));
        assert_eq!(legacy.duration, Some(62.5));
        assert_eq!((legacy.width, legacy.height), (Some(3000), Some(4000)));
    }
}
