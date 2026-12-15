use std::collections::{BTreeMap, BTreeSet};

use crate::model::{
    ImmichStackState, LibrarySnapshot, Presence, Provider, ResourceRole, ScanAccess, StoredAsset,
    TransferPhase, TransferReceipt, UnifiedPhoto, normalize_sha1,
};

fn root(parent: &[usize], mut i: usize) -> usize {
    while parent[i] != i {
        i = parent[i];
    }
    i
}
fn join(parent: &mut [usize], a: usize, b: usize) {
    let x = root(parent, a);
    let y = root(parent, b);
    parent[x.max(y)] = x.min(y);
}
pub(crate) fn group_presence(group: &[StoredAsset], snapshots: &[LibrarySnapshot]) -> Presence {
    let current = |p| snapshot_current(snapshots, p);
    let indexed = |p| snapshot_indexed(snapshots, p);
    let apple = group.iter().any(|a| a.key.provider == Provider::Apple);
    let immich = group.iter().any(|a| a.key.provider == Provider::Immich);
    let complete = group.iter().all(StoredAsset::fingerprints_complete);
    let amazon_indexed =
        !snapshots.iter().any(|s| s.provider == Provider::Amazon) || indexed(Provider::Amazon);
    let scopes: BTreeSet<_> = group
        .iter()
        .map(|a| (a.key.provider, a.key.scope.as_str()))
        .collect();
    let several_accounts = scopes.len()
        > scopes
            .iter()
            .map(|(provider, _)| provider)
            .collect::<BTreeSet<_>>()
            .len();
    if group.iter().any(|a| a.is_offline) {
        Presence::Unverified
    } else if several_accounts {
        scoped_presence(group, snapshots, &scopes)
    } else if group.iter().any(|a| a.key.provider == Provider::Amazon) {
        let providers: BTreeSet<_> = group.iter().map(|a| a.key.provider).collect();
        if !current(Provider::Amazon) {
            Presence::Unverified
        } else if providers.len() == 1 {
            Presence::Amazon
        } else if complete
            && providers.iter().all(|p| current(*p))
            && providers
                .iter()
                .all(|p| checksum_counts(group, *p) == checksum_counts(group, Provider::Amazon))
        {
            Presence::Multiple
        } else {
            Presence::Unverified
        }
    } else if apple && immich {
        if !current(Provider::Apple) || !current(Provider::Immich) {
            Presence::Unverified
        } else if complete
            && checksum_counts(group, Provider::Apple) == checksum_counts(group, Provider::Immich)
        {
            Presence::Both
        } else {
            Presence::Partial
        }
    } else if apple
        && complete
        && current(Provider::Apple)
        && indexed(Provider::Immich)
        && amazon_indexed
    {
        Presence::AppleOnly
    } else if immich
        && complete
        && current(Provider::Immich)
        && indexed(Provider::Apple)
        && amazon_indexed
    {
        Presence::ImmichOnly
    } else {
        Presence::Unverified
    }
}

fn scoped_presence(
    group: &[StoredAsset],
    snapshots: &[LibrarySnapshot],
    scopes: &BTreeSet<(Provider, &str)>,
) -> Presence {
    let scoped_current = scopes.iter().all(|(provider, scope)| {
        let mut matching = snapshots
            .iter()
            .filter(|s| s.provider == *provider && s.scope == *scope);
        matching
            .next()
            .is_some_and(|s| s.access != ScanAccess::Unavailable && s.scanned_at.is_some())
            && matching.next().is_none()
    });
    let mut inventories = scopes.iter().map(|(provider, scope)| {
        let mut counts = BTreeMap::new();
        for asset in group
            .iter()
            .filter(|a| a.key.provider == *provider && a.key.scope == *scope)
        {
            for checksum in asset
                .originals()
                .filter_map(|r| normalize_sha1(r.sha1.as_deref()))
            {
                *counts.entry(checksum).or_insert(0usize) += 1;
            }
        }
        counts
    });
    let originals = inventories.next().unwrap_or_default();
    if scoped_current
        && group.iter().all(StoredAsset::fingerprints_complete)
        && !originals.is_empty()
        && inventories.all(|inventory| inventory == originals)
    {
        Presence::Multiple
    } else {
        Presence::Unverified
    }
}

fn checksum_counts(assets: &[StoredAsset], provider: Provider) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for asset in assets.iter().filter(|a| a.key.provider == provider) {
        for checksum in asset
            .originals()
            .filter_map(|r| normalize_sha1(r.sha1.as_deref()))
        {
            *counts.entry(checksum).or_default() += 1;
        }
    }
    counts
}
fn catalog_assets(snapshots: &[LibrarySnapshot]) -> Vec<StoredAsset> {
    let mut by_key = BTreeMap::new();
    for snapshot in snapshots {
        for asset in &snapshot.assets {
            if snapshot.gallery_includes(asset) {
                by_key.insert(asset.key.clone(), asset.clone());
            }
        }
    }
    by_key.into_values().collect()
}
#[must_use]
pub fn catalog(snapshots: &[LibrarySnapshot], receipts: &[TransferReceipt]) -> Vec<UnifiedPhoto> {
    let assets = catalog_assets(snapshots);
    let mut parent: Vec<_> = (0..assets.len()).collect();
    let mut owner = BTreeMap::new();
    for (i, asset) in assets.iter().enumerate() {
        for checksum in asset.checksums() {
            if let Some(&other) = owner.get(&checksum) {
                join(&mut parent, i, other);
            } else {
                owner.insert(checksum, i);
            }
        }
    }
    let indices: BTreeMap<_, _> = assets
        .iter()
        .enumerate()
        .map(|(i, a)| (&a.key, i))
        .collect();
    for receipt in receipts
        .iter()
        .filter(|r| r.phase != TransferPhase::Copying)
    {
        let valid: Vec<_> = receipt
            .source
            .iter()
            .chain(&receipt.destination)
            .filter_map(|member| {
                let i = *indices.get(&member.key)?;
                (assets[i].fingerprints_complete()
                    && !member.checksums().is_empty()
                    && assets[i].checksums() == member.checksums())
                .then_some(i)
            })
            .collect();
        if let Some(&first) = valid.first() {
            for &i in &valid {
                join(&mut parent, first, i);
            }
        }
    }
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (i, asset) in assets.into_iter().enumerate() {
        groups.entry(root(&parent, i)).or_default().push(asset);
    }
    let mut photos: Vec<_> = groups
        .into_values()
        .map(|group| {
            let presence = group_presence(&group, snapshots);
            UnifiedPhoto {
                assets: group,
                presence,
            }
        })
        .collect();
    let date = |p: &UnifiedPhoto| {
        p.assets
            .iter()
            .filter_map(|a| a.captured_at)
            .max_by(f64::total_cmp)
            .unwrap_or(f64::MIN)
    };
    photos.sort_by(|a, b| {
        date(b)
            .total_cmp(&date(a))
            .then_with(|| a.assets[0].key.cmp(&b.assets[0].key))
    });
    photos
}

fn snapshot_current(snapshots: &[LibrarySnapshot], provider: Provider) -> bool {
    let matching: Vec<_> = snapshots
        .iter()
        .filter(|s| s.provider == provider)
        .collect();
    !matching.is_empty()
        && matching
            .iter()
            .all(|s| s.access != ScanAccess::Unavailable && s.scanned_at.is_some())
}
fn snapshot_indexed(snapshots: &[LibrarySnapshot], provider: Provider) -> bool {
    let matching: Vec<_> = snapshots
        .iter()
        .filter(|s| s.provider == provider)
        .collect();
    !matching.is_empty() && matching.iter().all(|s| s.completely_indexed())
}

/// Group explicit stacks and unambiguous, same-name originals at the exact capture
/// instant. Never match just a basename, day, or nearby timestamp (bursts/reused names).
#[must_use]
pub fn photos(snapshots: &[LibrarySnapshot], receipts: &[TransferReceipt]) -> Vec<UnifiedPhoto> {
    grouped(snapshots, receipts)
        .into_iter()
        .map(|(photo, _)| photo)
        .collect()
}

pub(crate) fn grouped(
    snapshots: &[LibrarySnapshot],
    receipts: &[TransferReceipt],
) -> Vec<(UnifiedPhoto, bool)> {
    let photos = catalog(snapshots, receipts);
    let mut parent: Vec<_> = (0..photos.len()).collect();
    let current: BTreeSet<_> = snapshots
        .iter()
        .filter(|s| s.access != ScanAccess::Unavailable)
        .map(|s| (s.provider, s.scope.as_str()))
        .collect();
    join_stacks(&photos, &current, &mut parent);
    let mut candidates: BTreeMap<_, BTreeMap<Provider, BTreeSet<usize>>> = BTreeMap::new();
    for (i, photo) in photos.iter().enumerate() {
        for asset in &photo.assets {
            let Some(date) = asset.captured_at.filter(|d| d.is_finite()) else {
                continue;
            };
            if asset.is_offline
                || !current.contains(&(asset.key.provider, asset.key.scope.as_str()))
            {
                continue;
            }
            for r in asset
                .originals()
                .filter(|r| matches!(r.role, ResourceRole::Image | ResourceRole::RawImage))
            {
                let name = r.name.to_lowercase();
                if name.is_empty() {
                    continue;
                }
                let role = r.role == ResourceRole::RawImage;
                candidates
                    .entry((name, date.to_bits(), role))
                    .or_default()
                    .entry(asset.key.provider)
                    .or_default()
                    .insert(root(&parent, i));
            }
        }
    }
    let mut hashes: BTreeMap<usize, BTreeMap<(String, bool), BTreeSet<String>>> = BTreeMap::new();
    for (i, photo) in photos.iter().enumerate() {
        let inventory = hashes.entry(root(&parent, i)).or_default();
        for resource in photo.assets.iter().flat_map(StoredAsset::originals) {
            if let Some(hash) = normalize_sha1(resource.sha1.as_deref()) {
                inventory
                    .entry((
                        resource.name.to_lowercase(),
                        resource.role == ResourceRole::RawImage,
                    ))
                    .or_default()
                    .insert(hash);
            }
        }
    }
    // Compute all candidates before joining: a duplicate in one library remains
    // ambiguous, instead of becoming unique as earlier candidates are merged.
    for providers in candidates.values() {
        let (Some(a), Some(b)) = (
            providers.get(&Provider::Apple),
            providers.get(&Provider::Immich),
        ) else {
            continue;
        };
        if a.len() != 1 || b.len() != 1 {
            continue;
        }
        let (Some(&a), Some(&b)) = (a.first(), b.first()) else {
            continue;
        };
        let left = root(&parent, a);
        let right = root(&parent, b);
        if left == right {
            continue;
        }
        let conflict = hashes.get(&left).is_some_and(|a| {
            hashes.get(&right).is_some_and(|b| {
                a.iter()
                    .any(|(key, values)| b.get(key).is_some_and(|other| values != other))
            })
        });
        if !conflict {
            join(&mut parent, left, right);
            let removed = hashes.remove(&left.max(right)).unwrap_or_default();
            let kept = hashes.entry(left.min(right)).or_default();
            for (key, values) in removed {
                kept.entry(key).or_default().extend(values);
            }
        }
    }
    let mut groups: BTreeMap<usize, (UnifiedPhoto, bool)> = BTreeMap::new();
    for (i, photo) in photos.into_iter().enumerate() {
        let key = root(&parent, i);
        if let Some((group, merged)) = groups.get_mut(&key) {
            *merged = true;
            group.assets.extend(photo.assets);
            group.presence = Presence::Unverified;
        } else {
            groups.insert(key, (photo, false));
        }
    }
    groups.into_values().collect()
}

fn join_stacks(
    photos: &[UnifiedPhoto],
    current: &BTreeSet<(Provider, &str)>,
    parent: &mut [usize],
) {
    let mut stacks: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (i, photo) in photos.iter().enumerate() {
        for asset in &photo.assets {
            if asset.key.provider == Provider::Immich
                && asset.immich_stack == ImmichStackState::Stacked
                && !asset.is_offline
                && current.contains(&(asset.key.provider, asset.key.scope.as_str()))
                && let Some(stack) = &asset.immich_stack_membership
            {
                stacks
                    .entry((&asset.key.scope, &stack.id))
                    .or_default()
                    .push((i, stack));
            }
        }
    }
    for members in stacks.values() {
        let (first, info) = members[0];
        // Contradictory inventory does not establish a grouping. Missing private
        // members are never fetched or surfaced through the stack relationship.
        if members.iter().all(|(_, s)| *s == info) {
            for (i, _) in members {
                join(parent, first, *i);
            }
        }
    }
}
