pub mod analysis_store;
pub mod browse;
pub mod organization;
pub mod search;
pub use suwop_domain::{folding, insight, metadata, model, unify};

mod assets;
mod bursts;
mod changes;
pub mod choice;
mod confirmed;
mod copy;
mod epoch;
pub mod facets;
pub mod facts;
#[cfg(any(test, feature = "test-support"))]
pub mod fixture;
mod intake;
mod materialize;
mod operable;
mod past;
mod pool;
mod scan;
mod selection;
mod tx;
pub use assets::{AssetPk, ScopeId, Upsert, UpsertReport};
pub use bursts::BurstPhoto;
pub use changes::{ChangeSeq, ChangeSet, Changes, ExistingAssets, PhotoId};
pub use epoch::CATALOG_EPOCH;
pub use pool::Catalog;
pub use scan::{ChangeToken, ScanEnd, ScanId, ScanReport};
pub use suwop_domain::presence::{PresenceClass, ScopeFlags, presence};
pub use tx::{CommitError, Committed, ReadTx, WriteTx};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreError {
    UnsupportedCatalogVersion,
    Storage,
    Invalid,
    Stale,
}
impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnsupportedCatalogVersion => "UNSUPPORTED_CATALOG_VERSION",
            Self::Storage => "CATALOG_STORAGE",
            Self::Invalid => "INVALID_CATALOG_INPUT",
            Self::Stale => "STALE_CATALOG_WRITE",
        })
    }
}
impl std::error::Error for StoreError {}
impl From<rusqlite::Error> for StoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}
impl From<std::io::Error> for StoreError {
    fn from(_: std::io::Error) -> Self {
        Self::Storage
    }
}
impl From<serde_json::Error> for StoreError {
    fn from(_: serde_json::Error) -> Self {
        Self::Invalid
    }
}
type Result<T> = std::result::Result<T, StoreError>;

pub mod albums;
pub mod fences;
pub mod journal;
#[cfg(test)]
#[path = "../tests/unit/operable.rs"]
mod operable_agreement;
mod outbox;
pub mod receipts;
mod recover;
pub mod session;
pub mod settings;
pub mod stage;
#[cfg(test)]
#[path = "../tests/unit/stored_codes.rs"]
mod stored_codes;
#[cfg(test)]
#[path = "../tests/unit/catalog.rs"]
mod tests;
pub mod trash;
