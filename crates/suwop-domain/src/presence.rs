use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Presence, Provider, StoredAsset, normalize_sha1};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum PresenceClass {
    Offline,
    Merged,
    MultiScope,
    MultiScopeConsistent,
    AmazonOnly,
    AmazonMixed,
    AmazonConsistent,
    Pair,
    PairConsistent,
    AppleSolo,
    AppleComplete,
    ImmichSolo,
    ImmichComplete,
}
#[derive(Debug, Default)]
pub struct ScopeFlags {
    pub current: u64,
    pub indexed: u64,
    pub providers: [u64; 3],
}
#[must_use]
pub fn presence(class: PresenceClass, mask: u64, flags: &ScopeFlags) -> Presence {
    use PresenceClass as C;
    let [apple, immich, amazon] = flags.providers;
    let current = |bits| bits != 0 && flags.current & bits == bits;
    let indexed = |bits| flags.indexed & bits == bits;
    match class {
        C::MultiScopeConsistent if current(mask) => Presence::Multiple,
        C::AmazonOnly if current(amazon) => Presence::Amazon,
        C::AmazonConsistent if flags.providers.iter().all(|&p| p & mask == 0 || current(p)) => {
            Presence::Multiple
        }
        C::PairConsistent if current(apple) && current(immich) => Presence::Both,
        C::Pair if current(apple) && current(immich) => Presence::Partial,
        C::AppleComplete if current(apple) && immich != 0 && indexed(immich | amazon) => {
            Presence::AppleOnly
        }
        C::ImmichComplete if current(immich) && apple != 0 && indexed(apple | amazon) => {
            Presence::ImmichOnly
        }
        _ => Presence::Unverified,
    }
}
pub fn class(group: &[StoredAsset], merged: bool) -> PresenceClass {
    use PresenceClass as C;
    if merged {
        return C::Merged;
    }
    if group.iter().any(|a| a.is_offline) {
        return C::Offline;
    }
    let complete = group.iter().all(StoredAsset::fingerprints_complete);
    let mut inventories = BTreeMap::new();
    let mut providers = BTreeSet::new();
    for a in group {
        providers.insert(a.key.provider);
        let counts = inventories
            .entry((a.key.provider, &a.key.scope))
            .or_insert_with(BTreeMap::new);
        for hash in a
            .originals()
            .filter_map(|r| normalize_sha1(r.sha1.as_deref()))
        {
            *counts.entry(hash).or_insert(0usize) += 1;
        }
    }
    let consistent = complete
        && inventories
            .values()
            .all(|v| Some(v) == inventories.values().next());
    if inventories.len() > providers.len() {
        if consistent {
            C::MultiScopeConsistent
        } else {
            C::MultiScope
        }
    } else if providers.contains(&Provider::Amazon) {
        if providers.len() == 1 {
            C::AmazonOnly
        } else if consistent {
            C::AmazonConsistent
        } else {
            C::AmazonMixed
        }
    } else if providers.len() == 2 {
        if consistent {
            C::PairConsistent
        } else {
            C::Pair
        }
    } else if providers.contains(&Provider::Apple) {
        if complete {
            C::AppleComplete
        } else {
            C::AppleSolo
        }
    } else if complete {
        C::ImmichComplete
    } else {
        C::ImmichSolo
    }
}
