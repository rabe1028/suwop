use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    domain::{LibrarySnapshot, Presence, Provider, ResourceRole, ScanAccess, UnifiedPhoto},
    privacy::PublishedLibrary,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PhotoFilter {
    #[default]
    All,
    Favorites,
    Photos,
    Videos,
    Live,
    Raw,
}
/// Photos whose date of addition is unknown come last in both of its directions.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum PhotoSort {
    #[default]
    Newest,
    Oldest,
    Name,
    AddedNewest,
    AddedOldest,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum OriginalMatchFilter {
    MatchingCopies,
    NoMatch,
    NeedsReview,
}
impl OriginalMatchFilter {
    fn matches(self, presence: Presence) -> bool {
        match self {
            Self::MatchingCopies => matches!(presence, Presence::Both | Presence::Multiple),
            Self::NoMatch => matches!(presence, Presence::AppleOnly | Presence::ImmichOnly),
            Self::NeedsReview => matches!(
                presence,
                Presence::Amazon | Presence::Partial | Presence::Unverified
            ),
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::query::WindowSource>,
    pub query: String,
    pub filter: PhotoFilter,
    pub sort: PhotoSort,
    pub presence: Option<Presence>,
    pub original_match: Option<OriginalMatchFilter>,
    /// Match membership in the already projected gallery. Presence stays independent.
    pub provider: Option<Provider>,
    /// Filter the existing unified rows by exact storage membership.
    pub destination: Option<GalleryDestinationKey>,
    pub time_zone: Option<String>,
    /// The local day, such as 20261227, that "昨日" and "先月" count from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_day: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conditions: Option<crate::query::PhotoConditions>,
    /// Only applies to an album as the source, which ignores `sort`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_order: Option<crate::query::AlbumPhotoOrder>,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GalleryDestinationKey {
    pub provider: Provider,
    pub scope: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GalleryDestination {
    pub key: GalleryDestinationKey,
    pub host: Option<String>,
    pub label: Option<String>,
}
/// A cached store stays a choice exactly while it contributes a gallery member,
/// even without current access.
pub(crate) fn gallery_destinations(library: &PublishedLibrary) -> Vec<GalleryDestination> {
    library
        .snapshots
        .iter()
        .filter(|snapshot| {
            (snapshot.provider != Provider::Apple || snapshot.scope == library.apple_scope)
                && gallery_destination_available(snapshot)
        })
        .map(|snapshot| (snapshot.provider, snapshot.scope.as_str()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|(provider, scope)| GalleryDestination {
            key: GalleryDestinationKey {
                provider,
                scope: scope.into(),
            },
            host: (provider == Provider::Immich)
                .then(|| immich_host(scope))
                .flatten(),
            label: library
                .connection_names
                .iter()
                .find(|entry| entry.key.provider == provider && entry.key.scope == scope)
                .map(|entry| entry.name.clone()),
        })
        .collect()
}
fn gallery_destination_available(snapshot: &LibrarySnapshot) -> bool {
    snapshot.access != ScanAccess::Unavailable
        || snapshot
            .assets
            .iter()
            .any(|asset| snapshot.gallery_includes(asset))
}
fn immich_host(scope: &str) -> Option<String> {
    let (address, user_id) = scope.rsplit_once('#')?;
    crate::immich::valid_id(user_id).ok()?;
    let endpoint = crate::immich::endpoint(address, true).ok()?;
    let url = url::Url::parse(&endpoint).ok()?;
    let host = url.host_str()?;
    Some(
        url.port()
            .map_or_else(|| host.into(), |port| format!("{host}:{port}")),
    )
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BrowserView {
    #[serde(rename = "photoIDs")]
    pub photo_ids: Vec<String>,
    pub total: usize,
    pub favorites: usize,
    pub videos: usize,
    pub live: usize,
    pub raw: usize,
}
#[must_use]
pub fn photo_id(photo: &UnifiedPhoto) -> String {
    let mut keys: Vec<_> = photo
        .assets
        .iter()
        .map(|a| {
            let provider = match a.key.provider {
                crate::domain::Provider::Apple => "apple",
                crate::domain::Provider::Immich => "immich",
                crate::domain::Provider::Amazon => "amazon",
            };
            format!("{provider}|{}|{}", a.key.scope, a.key.asset_id)
        })
        .collect();
    keys.sort();
    keys.join("+")
}
fn has_role(photo: &UnifiedPhoto, role: ResourceRole) -> bool {
    photo
        .assets
        .iter()
        .flat_map(|a| &a.resources)
        .any(|r| r.role == role)
}
fn favorite(photo: &UnifiedPhoto) -> bool {
    photo.assets.iter().any(|a| a.is_favorite)
}
fn video(photo: &UnifiedPhoto) -> bool {
    has_role(photo, ResourceRole::Video) && !has_role(photo, ResourceRole::LiveVideo)
}
fn name(photo: &UnifiedPhoto) -> String {
    photo
        .assets
        .first()
        .map_or_else(String::new, |a| a.name.to_lowercase())
}
fn matches_query(
    photo: &UnifiedPhoto,
    captured_at: Option<f64>,
    tokens: &[String],
    time_zone: chrono_tz::Tz,
    description: Option<&String>,
) -> bool {
    let mut haystack = photo
        .assets
        .iter()
        .flat_map(|a| {
            std::iter::once(a.name.clone()).chain(a.resources.iter().map(|r| r.name.clone()))
        })
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if let Some(description) = description {
        haystack.push(' ');
        haystack.push_str(&description.to_lowercase());
    }
    if let Some(seconds) = captured_at {
        // Date search also supports year and month without downloading originals.
        #[allow(clippy::cast_possible_truncation)]
        if let Some(date) = DateTime::<Utc>::from_timestamp(seconds.floor() as i64, 0) {
            haystack.push_str(
                &date
                    .with_timezone(&time_zone)
                    .format(" %Y-%m-%d %Y年%m月%d日")
                    .to_string(),
            );
        }
    }
    tokens.iter().all(|token| haystack.contains(token))
}
/// The application passes the selected copy's date, including an explicit
/// unknown. Never borrow a different copy's date for search or sorting.
#[must_use]
pub fn browse_with_descriptions(
    photos: &[UnifiedPhoto],
    options: &BrowserOptions,
    dates: &BTreeMap<String, Option<f64>>,
    descriptions: &BTreeMap<String, String>,
) -> BrowserView {
    let displayed_date = |photo: &UnifiedPhoto| {
        dates
            .get(&photo_id(photo))
            .copied()
            .flatten()
            .filter(|d| d.is_finite())
    };
    let tokens: Vec<_> = options
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let time_zone = options
        .time_zone
        .as_deref()
        .and_then(|zone| zone.parse().ok())
        .unwrap_or(chrono_tz::UTC);
    let mut visible: Vec<_> = photos
        .iter()
        .filter(|photo| {
            options.presence.is_none_or(|p| p == photo.presence)
                && options
                    .original_match
                    .is_none_or(|filter| filter.matches(photo.presence))
                && options.provider.is_none_or(|provider| {
                    photo
                        .assets
                        .iter()
                        .any(|asset| asset.key.provider == provider)
                })
                && options.destination.as_ref().is_none_or(|destination| {
                    photo.assets.iter().any(|asset| {
                        asset.key.provider == destination.provider
                            && asset.key.scope == destination.scope
                    })
                })
                && match options.filter {
                    PhotoFilter::All => true,
                    PhotoFilter::Favorites => favorite(photo),
                    PhotoFilter::Photos => !video(photo),
                    PhotoFilter::Videos => video(photo),
                    PhotoFilter::Live => has_role(photo, ResourceRole::LiveVideo),
                    PhotoFilter::Raw => has_role(photo, ResourceRole::RawImage),
                }
                && matches_query(
                    photo,
                    displayed_date(photo),
                    &tokens,
                    time_zone,
                    descriptions.get(&photo_id(photo)),
                )
        })
        .collect();
    visible.sort_by(|a, b| {
        let order = match options.sort {
            PhotoSort::Name => name(a).cmp(&name(b)),
            _ => match (displayed_date(a), displayed_date(b)) {
                (Some(a), Some(b)) => {
                    if matches!(options.sort, PhotoSort::Newest | PhotoSort::AddedNewest) {
                        b.total_cmp(&a)
                    } else {
                        a.total_cmp(&b)
                    }
                }
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
        };
        order.then_with(|| photo_id(a).cmp(&photo_id(b)))
    });
    BrowserView {
        photo_ids: visible.into_iter().map(photo_id).collect(),
        total: photos.len(),
        favorites: photos.iter().filter(|p| favorite(p)).count(),
        videos: photos.iter().filter(|p| video(p)).count(),
        live: photos
            .iter()
            .filter(|p| has_role(p, ResourceRole::LiveVideo))
            .count(),
        raw: photos
            .iter()
            .filter(|p| has_role(p, ResourceRole::RawImage))
            .count(),
    }
}
