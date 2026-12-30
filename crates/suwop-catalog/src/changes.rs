use std::collections::BTreeSet;
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChangeSeq(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PhotoId(pub i64);
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ExistingAssets {
    #[default]
    Untouched,
    /// A single verified record with no difference except its favorite flag.
    FavoriteOnly,
    Modified,
}

#[derive(Debug, Default, Clone)]
pub struct ChangeSet {
    pub photos: BTreeSet<PhotoId>,
    pub album_writes: u32,
    pub selection_writes: u32,
    pub layout: bool,
    pub flags_changed: u32,
    pub added_writes: u32,
    pub overflow: bool,
    pub scopes_changed: bool,
    pub existing_assets: ExistingAssets,
}
#[derive(Debug, Clone)]
pub enum Changes {
    Reset(ChangeSeq),
    Since(ChangeSeq, Vec<ChangeSet>),
}
