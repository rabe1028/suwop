use super::AssetKey;
use crate::{domain::Provider, metadata::MetadataTarget};
use suwop_repository::{
    facts::CopyFacts,
    insight::{PlaceName, SceneLabel},
    metadata::{AssetMetadata, AssetPerson},
};

/// One stored copy of a photo. Only copies that the ordinary library shows are listed.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoCopy {
    pub key: AssetKey,
    /// Absent until a scan has read it.
    pub metadata: Option<AssetMetadata>,
    pub place: Option<PlaceName>,
    /// Absent until the scene has been classified.
    pub labels: Option<Vec<SceneLabel>>,
    /// Absent until the provider has been asked.
    pub people: Option<Vec<AssetPerson>>,
    /// Absent until the photo has been read for text.
    pub has_recognized_text: Option<bool>,
}

/// `Unread`: at least one copy has not been read yet. `Varies`: the copies have different
/// captions. `Truncated`: only the beginning of the caption is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum DescriptionIssue {
    Unread,
    Varies,
    Truncated,
}

/// The description of one `MetadataTarget`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PhotoDescription {
    /// Equals `MetadataTarget.id`.
    pub target: String,
    /// The value the provider holds. Absent if unknown or if the copies differ, empty if known
    /// to be empty.
    pub caption: Option<String>,
    /// The description that only this app keeps. Absent if none was written.
    pub app_description: Option<String>,
    /// What an editor of the description may start from: the app's own for Apple Photos, else the
    /// caption. Absent if saving it could lose an unseen caption.
    pub draft: Option<String>,
    pub issue: Option<DescriptionIssue>,
}

type Known = (AssetKey, CopyFacts);

impl From<Known> for PhotoCopy {
    fn from((key, facts): Known) -> Self {
        Self {
            key,
            metadata: facts.metadata,
            place: facts.place,
            labels: facts.labels,
            people: facts.people,
            has_recognized_text: facts.has_recognized_text,
        }
    }
}

pub(super) fn pixels(copies: &[Known], key: &AssetKey) -> (Option<u32>, Option<u32>) {
    copies
        .iter()
        .find(|(shown, _)| shown == key)
        .and_then(|(_, facts)| facts.metadata.as_ref())
        .map_or((None, None), |known| (known.width, known.height))
}

/// Leaves out a target that has a copy whose facts may not be shown.
pub(super) fn descriptions(targets: &[MetadataTarget], copies: &[Known]) -> Vec<PhotoDescription> {
    targets
        .iter()
        .filter_map(|target| {
            let members = target.keys.iter().map(|key| {
                let (_, facts) = copies.iter().find(|(shown, _)| shown == key)?;
                Some(facts)
            });
            Some(describe(target, &members.collect::<Option<Vec<_>>>()?))
        })
        .collect()
}

fn describe(target: &MetadataTarget, copies: &[&CopyFacts]) -> PhotoDescription {
    let (caption, issue) = caption(copies);
    let app_description = app_description(copies);
    PhotoDescription {
        target: target.id.clone(),
        draft: if target.provider == Provider::Apple {
            Some(app_description.clone().unwrap_or_default())
        } else {
            caption.clone().filter(|_| issue.is_none())
        },
        caption,
        app_description,
        issue,
    }
}

fn caption(copies: &[&CopyFacts]) -> (Option<String>, Option<DescriptionIssue>) {
    let known = copies.iter().map(|copy| {
        let metadata = copy.metadata.as_ref()?;
        let truncated = metadata.caption_truncated == Some(true);
        Some((metadata.caption.as_ref()?, truncated))
    });
    let Some(known) = known.collect::<Option<Vec<_>>>() else {
        return (None, Some(DescriptionIssue::Unread));
    };
    let Some((first, _)) = known.first() else {
        return (None, Some(DescriptionIssue::Unread));
    };
    if known.iter().any(|(caption, _)| caption != first) {
        return (None, Some(DescriptionIssue::Varies));
    }
    let truncated = known.iter().any(|(_, truncated)| *truncated);
    (
        Some((*first).clone()),
        truncated.then_some(DescriptionIssue::Truncated),
    )
}

/// Different ones are joined, because an edit replaces them all and none may vanish unseen.
fn app_description(copies: &[&CopyFacts]) -> Option<String> {
    let mut texts: Vec<&str> = vec![];
    for text in copies
        .iter()
        .filter_map(|copy| copy.app_description.as_deref())
    {
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
    (!texts.is_empty()).then(|| texts.join("\n"))
}
