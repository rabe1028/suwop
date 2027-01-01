use crate::{
    model::{AssetKey, Provider, ScanAccess},
    operability::Blocks,
};
use sha2::{Digest, Sha256};

/// Eight bytes keep the rows and indexes of a large library small.
#[must_use]
pub fn short_digest(text: &str) -> i64 {
    let mut head = [0; 8];
    head.copy_from_slice(&Sha256::digest(text.as_bytes())[..8]);
    i64::from_be_bytes(head)
}
/// A limited scan can remove a photo and a later one can bring it back, so
/// analysis follows this name instead of the catalog row. Amazon photos are
/// never analyzed and have none.
pub fn analysis_id(key: &AssetKey) -> serde_json::Result<Option<i64>> {
    if key.provider == Provider::Amazon {
        return Ok(None);
    }
    Ok(Some(short_digest(&serde_json::to_string(key)?)))
}

#[derive(Debug, Clone, Copy)]
pub struct AnalysisCandidate {
    pub provider: Provider,
    pub eligible: bool,
    pub blocks: Blocks,
    pub duplicate_in_scan: bool,
    pub library: ScanAccess,
    pub scanning: bool,
}
impl AnalysisCandidate {
    /// A granted presentation is for the person looking at it now. Analysis
    /// outlives that, so a granted photo keeps out while any block remains.
    #[must_use]
    pub fn analyzable(&self) -> bool {
        self.provider != Provider::Amazon
            && self.eligible
            && self.blocks.hard == 0
            && self.blocks.soft == 0
            && !self.duplicate_in_scan
            && (self.library != ScanAccess::Unavailable || self.scanning)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANDIDATE: AnalysisCandidate = AnalysisCandidate {
        provider: Provider::Apple,
        eligible: true,
        blocks: Blocks {
            hard: 0,
            soft: 0,
            operate: 0,
        },
        duplicate_in_scan: false,
        library: ScanAccess::Full,
        scanning: false,
    };

    #[test]
    fn a_granted_presentation_is_not_analyzed_while_blocked() {
        assert!(CANDIDATE.analyzable());
        for (hard, soft) in [(1, 0), (0, 1)] {
            let blocked = AnalysisCandidate {
                blocks: Blocks {
                    hard,
                    soft,
                    operate: 0,
                },
                ..CANDIDATE
            };
            assert!(!blocked.analyzable());
        }
        let duplicate = AnalysisCandidate {
            duplicate_in_scan: true,
            ..CANDIDATE
        };
        assert!(!duplicate.analyzable());
    }

    #[test]
    fn an_operation_in_progress_does_not_stop_analysis() {
        let busy = AnalysisCandidate {
            blocks: Blocks {
                hard: 0,
                soft: 0,
                operate: 1,
            },
            ..CANDIDATE
        };
        assert!(busy.analyzable());
    }

    #[test]
    fn an_unavailable_library_is_analyzed_only_while_it_is_scanned() {
        let unavailable = AnalysisCandidate {
            library: ScanAccess::Unavailable,
            ..CANDIDATE
        };
        assert!(!unavailable.analyzable());
        assert!(
            AnalysisCandidate {
                scanning: true,
                ..unavailable
            }
            .analyzable()
        );
    }

    #[test]
    fn hidden_photos_and_amazon_photos_are_not_analyzed() {
        let hidden = AnalysisCandidate {
            eligible: false,
            ..CANDIDATE
        };
        let amazon = AnalysisCandidate {
            provider: Provider::Amazon,
            ..CANDIDATE
        };
        assert!(!hidden.analyzable());
        assert!(!amazon.analyzable());
    }

    #[test]
    fn the_analysis_name_of_a_photo_never_changes() -> serde_json::Result<()> {
        let key = AssetKey {
            provider: Provider::Apple,
            scope: "library".into(),
            asset_id: "one".into(),
        };
        assert_eq!(
            analysis_id(&key)?,
            Some(0xf211_81a1_4ed8_582e_u64.cast_signed())
        );
        let amazon = AssetKey {
            provider: Provider::Amazon,
            ..key
        };
        assert_eq!(analysis_id(&amazon)?, None);
        Ok(())
    }
}
