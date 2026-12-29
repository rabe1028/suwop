use crate::model::ScanAccess;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeToken(pub Vec<u8>);
impl ChangeToken {
    /// Changes since a token say nothing about photos the scan could not see.
    #[must_use]
    pub fn replayable(self, access: ScanAccess) -> Option<Self> {
        (access == ScanAccess::Full).then_some(self)
    }
}

#[derive(Debug, Clone)]
pub enum ScanEnd {
    Full {
        access: ScanAccess,
        scanned_at: f64,
        token: Option<ChangeToken>,
    },
    Delta {
        token: ChangeToken,
    },
}
impl ScanEnd {
    /// Finishing removes every photo the scan did not see, so a library that
    /// could not be read must never finish.
    #[must_use]
    pub fn may_finish(&self) -> bool {
        match self {
            Self::Full {
                access, scanned_at, ..
            } => *access != ScanAccess::Unavailable && scanned_at.is_finite(),
            Self::Delta { .. } => true,
        }
    }

    #[must_use]
    pub fn sees_whole_library(&self) -> bool {
        match self {
            Self::Full { access, .. } => *access == ScanAccess::Full,
            Self::Delta { .. } => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full(access: ScanAccess, scanned_at: f64) -> ScanEnd {
        ScanEnd::Full {
            access,
            scanned_at,
            token: None,
        }
    }

    #[test]
    fn a_scan_finishes_only_with_a_readable_library_and_a_real_time() {
        assert!(full(ScanAccess::Full, 1.).may_finish());
        assert!(full(ScanAccess::Limited, 1.).may_finish());
        assert!(!full(ScanAccess::Unavailable, 1.).may_finish());
        assert!(!full(ScanAccess::Full, f64::NAN).may_finish());
        assert!(!full(ScanAccess::Full, f64::INFINITY).may_finish());
    }

    #[test]
    fn a_limited_scan_neither_sees_everything_nor_keeps_its_token() {
        let token = || ChangeToken(vec![1]);
        assert!(!full(ScanAccess::Limited, 1.).sees_whole_library());
        assert!(full(ScanAccess::Full, 1.).sees_whole_library());
        assert!(ScanEnd::Delta { token: token() }.sees_whole_library());
        assert_eq!(token().replayable(ScanAccess::Full), Some(token()));
        assert_eq!(token().replayable(ScanAccess::Limited), None);
        assert_eq!(token().replayable(ScanAccess::Unavailable), None);
    }
}
