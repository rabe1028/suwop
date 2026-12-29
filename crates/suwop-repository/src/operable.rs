/// `suwop_domain::operability::operable` for queries that list many assets.
/// `tests/unit/operable.rs` checks that both give the same answer.
macro_rules! operable {
    ($asset:literal) => {
        concat!(
            "(",
            $asset,
            ".eligible AND ",
            $asset,
            ".operate_blocks=0 AND NOT ",
            $asset,
            ".duplicate_in_scan)"
        )
    };
}

/// `suwop_domain::operability::selectable` for the same queries.
macro_rules! selectable {
    ($asset:literal, $scope:literal, $apple_open:literal) => {
        concat!(
            "(",
            $crate::operable::operable!($asset),
            " AND (",
            $apple_open,
            " OR ",
            $scope,
            ".provider<>0))"
        )
    };
}

/// An operable asset whose original may be read without asking anyone. Any
/// fence row disqualifies it, including one that is currently satisfied.
macro_rules! readable_original {
    ($asset:literal, $scope:literal) => {
        concat!(
            "(",
            $crate::operable::operable!($asset),
            " AND ",
            $asset,
            ".photo_id IS NOT NULL AND ",
            $asset,
            ".inventory_complete AND NOT ",
            $asset,
            ".is_offline AND NOT EXISTS(SELECT 1 FROM fence f WHERE f.provider=",
            $scope,
            ".provider AND f.scope=",
            $scope,
            ".name AND f.native_id=",
            $asset,
            ".native_id))"
        )
    };
}

pub(crate) use {operable, readable_original, selectable};
