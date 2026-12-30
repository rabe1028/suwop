//! Findings of the device or the app about one revision of a photo.
mod intake;

use crate::{
    metadata::{AssetPerson, cut, distinct_words, known_people, named},
    model::{AssetKey, StoredAsset},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum InsightKind {
    Text,
    Place,
    Scene,
    People,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SceneLabel {
    Documents,
    Receipts,
    QrCodes,
    Handwriting,
    Illustrations,
}

impl SceneLabel {
    pub const ALL: [Self; 5] = [
        Self::Documents,
        Self::Receipts,
        Self::QrCodes,
        Self::Handwriting,
        Self::Illustrations,
    ];

    /// The words that find a label. The first one is the name to show.
    #[must_use]
    pub const fn names(self) -> &'static [&'static str] {
        match self {
            Self::Documents => &["書類", "ドキュメント", "document"],
            Self::Receipts => &["レシート", "領収書", "receipt"],
            Self::QrCodes => &["QRコード", "qr code"],
            Self::Handwriting => &["手書き", "handwriting"],
            Self::Illustrations => &["イラスト", "illustration"],
        }
    }
}

/// Names from the whole to the part, such as a country, a state, a city and a street.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaceName {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,
    /// A landmark or a facility.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    deny_unknown_fields,
    rename_all = "camelCase"
)]
pub enum InsightOutcome {
    /// Empty text means that the photo shows none.
    Text {
        text: String,
    },
    Place {
        place: PlaceName,
    },
    /// Words let a search find what no label covers.
    Scene {
        labels: Vec<SceneLabel>,
        words: Vec<String>,
    },
    People {
        people: Vec<AssetPerson>,
    },
    Failed {
        kind: InsightKind,
        reason: String,
    },
}

const TEXT_BYTES: usize = 16 * 1024;
const NAME_BYTES: usize = 256;
const REASON_BYTES: usize = 512;

impl InsightOutcome {
    #[must_use]
    pub fn kind(&self) -> InsightKind {
        match self {
            Self::Text { .. } => InsightKind::Text,
            Self::Place { .. } => InsightKind::Place,
            Self::Scene { .. } => InsightKind::Scene,
            Self::People { .. } => InsightKind::People,
            Self::Failed { kind, .. } => *kind,
        }
    }

    /// Cuts the finding to what the catalog keeps.
    #[must_use]
    pub fn normalized(self) -> Self {
        match self {
            Self::Text { text } => Self::Text {
                text: cut(text.trim(), TEXT_BYTES).into(),
            },
            Self::Place { place } => Self::Place {
                place: place.normalized(),
            },
            Self::Scene { mut labels, words } => {
                labels.sort_unstable();
                labels.dedup();
                Self::Scene {
                    labels,
                    words: distinct_words(&words),
                }
            }
            Self::People { people } => Self::People {
                people: known_people(people),
            },
            Self::Failed { kind, reason } => Self::Failed {
                kind,
                reason: cut(reason.trim(), REASON_BYTES).into(),
            },
        }
    }
}

impl PlaceName {
    fn normalized(self) -> Self {
        let line = |name: Option<String>| named(&name?, NAME_BYTES);
        Self {
            country: line(self.country),
            state: line(self.state),
            city: line(self.city),
            district: line(self.district),
            name: line(self.name),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct InsightResult {
    pub key: AssetKey,
    /// The revision that was analyzed. A result for another revision is dropped.
    pub revision: String,
    pub outcome: InsightOutcome,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct InsightPage {
    pub assets: Vec<StoredAsset>,
    /// Continues after this page. Absent once every photo has been offered.
    pub next: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct InsightReceipt {
    pub saved: u32,
    /// Results for photos that changed or are no longer shown.
    pub stale: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct InsightProgress {
    pub pending: u32,
    pub done: u32,
    pub failed: u32,
}
