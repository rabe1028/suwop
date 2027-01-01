use super::{ReadTx, Result, SessionSnapshot, StoreError};

/// Asks for the photos that were taken in one burst with this one.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BurstLookup {
    pub id: i64,
}

/// In the order in which they were taken. Empty for a photo that is not part of a burst.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct BurstReply {
    pub seq: u64,
    pub photos: Vec<i64>,
    pub representative: Option<i64>,
}

const MOST_PHOTOS: usize = 4096;

impl BurstLookup {
    /// Only Apple tells of bursts, so nothing is known before its photos may be shown.
    pub fn read(&self, tx: &ReadTx<'_>, session: &SessionSnapshot, seq: u64) -> Result<BurstReply> {
        let mut photos = if session.apple_ok {
            tx.burst(self.id)?
        } else {
            vec![]
        };
        if photos.len() > MOST_PHOTOS {
            return Err(StoreError::Invalid);
        }
        if photos.len() < 2 || photos.iter().all(|photo| photo.id != self.id) {
            photos.clear();
        }
        Ok(BurstReply {
            seq,
            representative: photos.iter().find(|photo| photo.represents).map(|p| p.id),
            photos: photos.into_iter().map(|photo| photo.id).collect(),
        })
    }
}
