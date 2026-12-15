use crate::{ChangeSeq, ChangeSet, StoreError, materialize::Dirty};
use rusqlite::Connection;
#[derive(Debug)]
pub struct ReadTx<'a> {
    pub(crate) db: &'a Connection,
}
#[derive(Debug)]
pub struct WriteTx<'a> {
    pub(crate) db: &'a Connection,
    pub(crate) dirty: Dirty,
    pub(crate) changes: ChangeSet,
    pub(crate) apple_ok: bool,
    pub(crate) live: crate::journal::LiveWrites,
}
#[derive(Debug)]
pub struct Committed<T> {
    pub value: T,
    pub seq: ChangeSeq,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitError {
    Rejected(StoreError),
    Unknown(StoreError),
}
impl From<StoreError> for CommitError {
    fn from(e: StoreError) -> Self {
        Self::Rejected(e)
    }
}
impl std::fmt::Display for CommitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for CommitError {}
