use crate::model::Provider;

/// How many holds of each strength an asset carries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Blocks {
    pub hard: i64,
    pub soft: i64,
    pub operate: i64,
}

/// Whether an asset belongs to the library, before any operation is considered.
#[derive(Debug, Clone, Copy)]
pub struct Admission {
    pub blocks: Blocks,
    pub duplicate_in_scan: bool,
    pub presentation_granted: bool,
    pub in_current_library: bool,
}
impl Admission {
    #[must_use]
    pub fn eligible(&self) -> bool {
        let unobstructed = self.blocks.soft == 0 && !self.duplicate_in_scan;
        self.in_current_library
            && self.blocks.hard == 0
            && (unobstructed || self.presentation_granted)
    }

    /// A Live Photo parent may be shown while its own Live holds are the only
    /// thing in the way.
    #[must_use]
    pub fn eligible_despite_live_holds(&self, live_holds: i64) -> bool {
        self.eligible()
            || (!self.duplicate_in_scan
                && self.blocks.hard == live_holds
                && self.blocks.operate == live_holds)
    }
}

/// Being shown is not enough to be operated on: a granted presentation keeps
/// its holds, and an identity seen twice in one scan names no single original.
#[must_use]
pub fn operable(eligible: bool, operate_blocks: i64, duplicate_in_scan: bool) -> bool {
    eligible && operate_blocks == 0 && !duplicate_in_scan
}

/// A photo is selected only when every copy of it passes this, so an action on
/// the selection never reaches a copy the person cannot act on.
#[must_use]
pub fn selectable(operable: bool, provider: Provider, apple_open: bool) -> bool {
    operable && (apple_open || provider != Provider::Apple)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Admission = Admission {
        blocks: Blocks {
            hard: 0,
            soft: 0,
            operate: 0,
        },
        duplicate_in_scan: false,
        presentation_granted: false,
        in_current_library: true,
    };

    #[test]
    fn a_grant_shows_soft_blocked_or_duplicate_assets_but_never_hard_blocked_ones() {
        let soft = Admission {
            blocks: Blocks {
                soft: 1,
                ..Blocks::default()
            },
            ..FREE
        };
        let hard = Admission {
            blocks: Blocks {
                hard: 1,
                ..Blocks::default()
            },
            ..FREE
        };
        let duplicate = Admission {
            duplicate_in_scan: true,
            ..FREE
        };
        assert!(FREE.eligible());
        for (blocked, shown_when_granted) in [(soft, true), (duplicate, true), (hard, false)] {
            assert!(!blocked.eligible());
            let granted = Admission {
                presentation_granted: true,
                ..blocked
            };
            assert_eq!(granted.eligible(), shown_when_granted);
        }
    }

    #[test]
    fn another_library_is_never_eligible() {
        let elsewhere = Admission {
            presentation_granted: true,
            in_current_library: false,
            ..FREE
        };
        assert!(!elsewhere.eligible());
    }

    #[test]
    fn live_holds_admit_a_parent_only_when_nothing_else_holds_it() {
        let held = |hard, operate, duplicate_in_scan| Admission {
            blocks: Blocks {
                hard,
                soft: 0,
                operate,
            },
            duplicate_in_scan,
            presentation_granted: true,
            ..FREE
        };
        assert!(held(2, 2, false).eligible_despite_live_holds(2));
        assert!(!held(3, 3, false).eligible_despite_live_holds(2));
        assert!(!held(2, 3, false).eligible_despite_live_holds(2));
        assert!(!held(2, 2, true).eligible_despite_live_holds(2));
    }

    #[test]
    fn a_shown_asset_is_operable_only_without_holds_or_duplicates() {
        assert!(operable(true, 0, false));
        assert!(!operable(false, 0, false));
        assert!(!operable(true, 1, false));
        assert!(!operable(true, 0, true));
    }
}
