//! Findings of the device or the app about one revision of a photo.
use crate::metadata::AssetPerson;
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
