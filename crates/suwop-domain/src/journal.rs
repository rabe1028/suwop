use crate::{model::AssetKey, protection::Fence};
use serde::{Serialize, de::DeserializeOwned};
use std::borrow::Cow;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JournalFamily {
    Import,
    Metadata,
    Live,
    Closure,
    Amazon = 5,
    ImmichVisibility,
    Protection,
    AppleVisibility,
    EditPaste,
    PendingUpload,
    UploadIntent,
    Trash,
    AppleTrash,
}
impl JournalFamily {
    /// The other families are history: a later record may refer to them.
    #[must_use]
    pub fn removable(self) -> bool {
        matches!(
            self,
            Self::Amazon
                | Self::AppleTrash
                | Self::EditPaste
                | Self::PendingUpload
                | Self::Protection
                | Self::Trash
                | Self::UploadIntent
        )
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Discharge,
    Retire,
    Restore = 3,
    Asset = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRecord;

/// What a record may ask about the records already saved. The storage answers
/// inside the transaction that will save the record.
pub trait JournalFacts {
    type Error: From<InvalidRecord>;
    fn record<R: JournalRecord>(&self, id: &str) -> Result<Option<R>, Self::Error>;
    fn retired(&self, batch: &str) -> Result<bool, Self::Error>;
    fn apple_library(&self) -> Result<Option<String>, Self::Error>;
}

pub trait JournalRecord: Serialize + DeserializeOwned {
    const FAMILY: JournalFamily;
    fn id(&self) -> Cow<'_, str>;
    fn phase(&self) -> i64;
    fn fences(&self) -> Vec<Fence> {
        vec![]
    }
    fn names(&self) -> Vec<String> {
        vec![]
    }
    fn subjects(&self) -> Vec<&AssetKey> {
        vec![]
    }
    fn refs(&self) -> Vec<(RefKind, String)> {
        vec![]
    }
    fn validate<F: JournalFacts>(&self, _prior: Option<&Self>, _facts: &F) -> Result<(), F::Error> {
        Ok(())
    }
    fn starts_attempt(&self, prior: Option<&Self>) -> bool {
        prior.is_none()
    }
    fn recovery(&self) -> Result<Option<Self>, InvalidRecord> {
        Ok(None)
    }
    fn changes_outcome(&self, _prior: &Self) -> bool {
        false
    }
}
pub trait Promotion<I: JournalRecord>: JournalRecord {
    fn matches_intent(&self, intent: &I) -> bool;
}

/// The Live Photo writes of one transaction. New work and the outcome of older
/// work are never saved together, and only one outcome is saved at a time.
#[derive(Debug, Default)]
pub struct LiveWrites {
    added: bool,
    outcomes: usize,
}
impl LiveWrites {
    pub fn admit<R: JournalRecord>(
        &mut self,
        record: &R,
        prior: Option<&R>,
    ) -> Result<(), InvalidRecord> {
        match (R::FAMILY, prior) {
            (JournalFamily::Live, Some(prior)) => {
                self.outcomes += usize::from(record.changes_outcome(prior));
            }
            (JournalFamily::Live | JournalFamily::Closure, None) => self.added = true,
            (JournalFamily::Closure, Some(_)) => return Err(InvalidRecord),
            _ => {}
        }
        self.validate()
    }
    pub fn validate(&self) -> Result<(), InvalidRecord> {
        if self.outcomes > 1 || self.added && self.outcomes != 0 {
            return Err(InvalidRecord);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize)]
    struct Live(u8);
    impl JournalRecord for Live {
        const FAMILY: JournalFamily = JournalFamily::Live;
        fn id(&self) -> Cow<'_, str> {
            "live".into()
        }
        fn phase(&self) -> i64 {
            0
        }
        fn changes_outcome(&self, prior: &Self) -> bool {
            self.0 != prior.0
        }
    }
    #[derive(Serialize, Deserialize)]
    struct Closure;
    impl JournalRecord for Closure {
        const FAMILY: JournalFamily = JournalFamily::Closure;
        fn id(&self) -> Cow<'_, str> {
            "closure".into()
        }
        fn phase(&self) -> i64 {
            0
        }
    }

    #[test]
    fn one_transaction_holds_new_live_work_or_one_outcome() {
        let mut added = LiveWrites::default();
        assert_eq!(added.admit(&Live(0), None), Ok(()));
        assert_eq!(added.admit(&Closure, None), Ok(()));
        assert_eq!(added.admit(&Live(1), Some(&Live(0))), Err(InvalidRecord));

        let mut settled = LiveWrites::default();
        assert_eq!(settled.admit(&Live(0), Some(&Live(0))), Ok(()));
        assert_eq!(settled.admit(&Live(1), Some(&Live(0))), Ok(()));
        assert_eq!(settled.admit(&Live(2), Some(&Live(1))), Err(InvalidRecord));
    }

    #[test]
    fn a_closure_is_never_rewritten() {
        assert_eq!(
            LiveWrites::default().admit(&Closure, Some(&Closure)),
            Err(InvalidRecord)
        );
    }
}
