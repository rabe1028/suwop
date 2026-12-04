use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    albums::{AlbumEdit, AlbumKey, AlbumMembershipExpectation, StoredAlbum},
    domain::{AppleVisibility, AssetKey, Provider, StoredAsset},
};

pub(crate) const STALE_FAVORITE: &str =
    "写真またはお気に入りが変更されたため保存しませんでした。一覧を更新してやり直してください。";
const STALE_ALBUM: &str = "アルバムの所属または写真が変更されたため保存しませんでした。一覧を更新してやり直してください。";
const STALE_METADATA: &str =
    "写真が変更されたためメタデータを保存しませんでした。一覧を更新してやり直してください。";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleFavoriteWitness {
    pub key: AssetKey,
    pub revision: String,
    pub is_favorite: bool,
}

impl AppleFavoriteWitness {
    pub(crate) fn matches(&self, asset: &StoredAsset) -> bool {
        self.key == asset.key
            && self.revision == asset.revision
            && self.is_favorite == asset.is_favorite
            && asset.apple_visibility == AppleVisibility::Visible
    }
}

impl From<&StoredAsset> for AppleFavoriteWitness {
    fn from(asset: &StoredAsset) -> Self {
        Self {
            key: asset.key.clone(),
            revision: asset.revision.clone(),
            is_favorite: asset.is_favorite,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct AppleAlbumMemberObservation {
    pub key: AssetKey,
    pub is_member: bool,
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AppleWriteCheck {
    Favorite {
        expected: Vec<AppleFavoriteWitness>,
        observed: Vec<StoredAsset>,
    },
    AlbumMembership {
        album: AlbumKey,
        observed_album: Option<AlbumKey>,
        keys: Vec<AssetKey>,
        expected_membership: AlbumMembershipExpectation,
        observed: Vec<AppleAlbumMemberObservation>,
    },
    Metadata {
        expected: Vec<StoredAsset>,
        observed: Vec<StoredAsset>,
    },
}

impl AppleWriteCheck {
    pub fn validate(&self) -> Result<(), String> {
        let (accepted, error) = match self {
            Self::Favorite { expected, observed } => (
                same_members(
                    expected,
                    observed,
                    |a| &a.key,
                    |a| &a.key,
                    AppleFavoriteWitness::matches,
                ),
                STALE_FAVORITE,
            ),
            Self::AlbumMembership {
                album,
                observed_album,
                keys,
                expected_membership,
                observed,
            } => (
                album.provider == Provider::Apple
                    && observed_album.as_ref() == Some(album)
                    && same_members(
                        keys,
                        observed,
                        |k| k,
                        |a| &a.key,
                        |key, asset| {
                            key.scope == album.scope && expected_membership.matches(asset.is_member)
                        },
                    ),
                STALE_ALBUM,
            ),
            Self::Metadata { expected, observed } => (
                !expected.is_empty()
                    && expected.len() == observed.len()
                    && expected.iter().zip(observed).all(|(before, fresh)| {
                        before.key.provider == Provider::Apple
                            && before.key == fresh.key
                            && before.revision == fresh.revision
                            && before.content_visible()
                            && fresh.content_visible()
                    }),
                STALE_METADATA,
            ),
        };
        if accepted { Ok(()) } else { Err(error.into()) }
    }
}

fn same_members<E, O>(
    expected: &[E],
    observed: &[O],
    expected_key: impl Fn(&E) -> &AssetKey,
    observed_key: impl Fn(&O) -> &AssetKey,
    matches: impl Fn(&E, &O) -> bool,
) -> bool {
    if expected.is_empty() || expected.len() != observed.len() {
        return false;
    }
    let observed: BTreeMap<_, _> = observed.iter().map(|o| (observed_key(o), o)).collect();
    let mut seen = BTreeSet::new();
    expected.iter().all(|item| {
        let key = expected_key(item);
        key.provider == Provider::Apple
            && seen.insert(key)
            && observed.get(key).is_some_and(|fresh| matches(item, fresh))
    })
}

pub(crate) fn validate_album_intent(album: &StoredAlbum, edit: &AlbumEdit) -> Result<(), String> {
    let Some(expectation) = edit.action.expected_membership() else {
        return Ok(());
    };
    let members: BTreeSet<_> = album.members.iter().collect();
    let mut seen = BTreeSet::new();
    if edit
        .keys
        .iter()
        .all(|key| seen.insert(key) && expectation.matches(members.contains(key)))
    {
        Ok(())
    } else {
        Err(STALE_ALBUM.into())
    }
}
