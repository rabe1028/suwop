use crate::facets::FacetKind;
use suwop_domain::{
    insight::InsightKind,
    journal::{JournalFamily, RefKind},
    model::{
        AppleVisibility, ImmichStackState, ImmichVisibility, Provider, ResourceRole, ScanAccess,
        TransferIntent, TransferPhase,
    },
    presence::PresenceClass,
    protection::FenceKind,
};

macro_rules! assert_codes {
    ($kind:ident { $($variant:ident = $code:literal),+ $(,)? }) => {
        $(assert_eq!($kind::$variant as i64, $code, stringify!($kind::$variant));)+
    };
}

#[test]
fn stored_asset_codes_never_change() {
    assert_codes!(Provider { Apple = 0, Immich = 1, Amazon = 2 });
    assert_codes!(ResourceRole {
        Image = 0,
        RawImage = 1,
        Video = 2,
        LiveVideo = 3,
        Auxiliary = 4,
    });
    assert_codes!(AppleVisibility { Unknown = 0, Visible = 1, Hidden = 2 });
    assert_codes!(ImmichVisibility { Timeline = 0, Archive = 1, Locked = 2 });
    assert_codes!(ImmichStackState { Unknown = 0, Unstacked = 1, Stacked = 2 });
    assert_codes!(ScanAccess { Full = 0, Limited = 1, Unavailable = 2 });
}

#[test]
fn stored_transfer_codes_never_change() {
    assert_codes!(TransferIntent { Copy = 0, Move = 1 });
    assert_codes!(TransferPhase {
        Copying = 0,
        Copied = 1,
        DeletingSource = 2,
        Moved = 3,
        DeletionUncertain = 4,
    });
}

#[test]
fn stored_presence_codes_never_change() {
    assert_codes!(PresenceClass {
        Offline = 0,
        Merged = 1,
        MultiScope = 2,
        MultiScopeConsistent = 3,
        AmazonOnly = 4,
        AmazonMixed = 5,
        AmazonConsistent = 6,
        Pair = 7,
        PairConsistent = 8,
        AppleSolo = 9,
        AppleComplete = 10,
        ImmichSolo = 11,
        ImmichComplete = 12,
    });
}

#[test]
fn stored_fence_codes_never_change() {
    assert_codes!(FenceKind {
        AppProtected = 0,
        LiveHeld = 1,
        MetadataIntentHold = 2,
        AppleVisibility = 3,
        ImmichVisibility = 4,
        TrashPending = 5,
        UncertainSource = 6,
        DeletingSource = 7,
        MetadataInFlight = 8,
    });
}

#[test]
fn stored_journal_codes_never_change() {
    assert_codes!(JournalFamily {
        Import = 0,
        Metadata = 1,
        Live = 2,
        Closure = 3,
        Amazon = 5,
        ImmichVisibility = 6,
        Protection = 7,
        AppleVisibility = 8,
        EditPaste = 9,
        PendingUpload = 10,
        UploadIntent = 11,
        Trash = 12,
        AppleTrash = 13,
    });
    assert_codes!(RefKind {
        Discharge = 0,
        Retire = 1,
        Restore = 3,
        Asset = 4,
    });
}

#[test]
fn stored_insight_codes_never_change() {
    assert_codes!(InsightKind { Text = 0, Place = 1, Scene = 2, People = 3 });
}

#[test]
fn stored_facet_codes_never_change() {
    assert_codes!(FacetKind { Keyword = 0, Person = 1, Place = 2, Label = 3 });
}
