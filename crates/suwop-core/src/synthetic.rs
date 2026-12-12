//! Seeded, metadata-only catalogs and replayable grouping events.
use crate::{
    amazon,
    app::{ConnectionSettings, SavedLibrary},
    apple_visibility as av,
    connections::ImmichConnection,
    domain::{
        AppleVisibility, AssetKey, FileSignature, ImmichStackMembership, ImmichStackState,
        LibrarySnapshot, PhotoResource, Provider, ResourceRole, ScanAccess, StoredAsset,
        TransferBundle, TransferFile, TransferIntent, TransferPhase, TransferReceipt,
    },
    editing, external_import as import, immich, immich_live_writes as live,
    immich_visibility as iv, metadata,
    protection::PersistentProtectedEntry,
    trash,
};
use serde::{Deserialize, Serialize};

const NOW: f64 = 1_780_000_000.;
const PHASES: [TransferPhase; 5] = [
    TransferPhase::Copying,
    TransferPhase::Copied,
    TransferPhase::DeletingSource,
    TransferPhase::Moved,
    TransferPhase::DeletionUncertain,
];

fn id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012x}")
}
fn mix(mut n: u64) -> u64 {
    n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    n ^ (n >> 31)
}
fn signature(asset: &StoredAsset) -> FileSignature {
    FileSignature {
        sha256: format!(
            "{:0>64}",
            asset.resources[0].sha1.as_deref().unwrap_or_default()
        ),
        bytes: asset.resources[0].bytes.unwrap_or_default(),
    }
}

fn asset(seed: u64, n: usize, snapshot: &LibrarySnapshot) -> StoredAsset {
    let slot = n % 20;
    let group = n - slot;
    let random = mix(seed.wrapping_add(group as u64));
    let original = match slot {
        10..=12 => n - 10,
        17 => group,
        14 if random.is_multiple_of(4) => group + 3,
        13 => group + 3,
        _ => n,
    };
    let name = if slot == 17 {
        format!("backup-{group}.HEIC")
    } else {
        format!("IMG_{:04}.HEIC", original % 10000)
    };
    let burst = matches!(slot, 5..=8) && random.is_multiple_of(5);
    let instant = if burst { group + 5 } else { original };
    let date = NOW
        - f64::from(u32::try_from(random % 200_000_000).unwrap_or_default())
        - f64::from(u8::try_from(instant % 20).unwrap_or_default()) * 30.
        + if burst {
            f64::from(u8::try_from(slot - 5).unwrap_or_default()) / 8.
        } else {
            0.
        };
    let stacked = matches!(slot, 12 | 15) && random.is_multiple_of(3);
    let key = AssetKey {
        provider: snapshot.provider,
        scope: snapshot.scope.clone(),
        asset_id: id(1000 + n),
    };
    let sha1 = (!matches!(slot, 3 | 13 | 18) && original != group + 3)
        .then(|| format!("{seed:016x}{original:024x}"));
    StoredAsset {
        immich_parent_revision: None,
        immich_visibility: (snapshot.provider == Provider::Immich)
            .then_some(iv::ImmichVisibility::Timeline),
        immich_stack: if stacked {
            ImmichStackState::Stacked
        } else if snapshot.provider == Provider::Immich {
            ImmichStackState::Unstacked
        } else {
            ImmichStackState::Unknown
        },
        immich_stack_membership: stacked.then(|| ImmichStackMembership {
            id: id(group + 15),
            primary_asset_id: id(1012 + group),
            asset_count: 2,
        }),
        apple_visibility: if snapshot.provider == Provider::Apple {
            AppleVisibility::Visible
        } else {
            AppleVisibility::Unknown
        },
        resources: vec![PhotoResource {
            id: key.asset_id.clone(),
            name: name.clone(),
            role: ResourceRole::Image,
            sha1,
            bytes: Some(2_000_000 + mix(original as u64) % 6_000_000),
        }],
        key,
        name,
        captured_at: Some(date),
        modified_at: Some(date),
        revision: format!("{seed}-{n}"),
        is_favorite: mix(random ^ original as u64).is_multiple_of(13),
        latitude: None,
        longitude: None,
        inventory_complete: true,
        is_offline: false,
        deletion_blockers: vec![],
    }
}

#[must_use]
pub fn gallery_batch(first: usize, count: usize) -> Vec<StoredAsset> {
    let snapshot = LibrarySnapshot {
        provider: Provider::Apple,
        scope: "apple".into(),
        assets: vec![],
        access: ScanAccess::Full,
        scanned_at: Some(NOW),
    };
    (first..first + count)
        .map(|i| {
            let mut a = asset(246, i / 10 * 20 + i % 10, &snapshot);
            a.captured_at =
                Some(NOW - f64::from(u32::try_from(i % 6200).unwrap_or_default()) * 86400.);
            a
        })
        .collect()
}

/// Ten Apple, seven Immich and three Amazon assets per twenty observations.
#[must_use]
pub fn generate(seed: u64, assets: usize) -> SavedLibrary {
    let mut state = SavedLibrary {
        schema_version: live::CURRENT_SCHEMA_VERSION,
        apple_scope: "apple".into(),
        ..Default::default()
    };
    for (provider, scope) in [
        (Provider::Apple, "apple"),
        (Provider::Immich, "immich"),
        (Provider::Amazon, "amazon"),
    ] {
        state.snapshots.push(LibrarySnapshot {
            provider,
            scope: scope.into(),
            assets: vec![],
            access: ScanAccess::Full,
            scanned_at: Some(NOW),
        });
    }
    for n in 0..assets {
        let snapshot = &mut state.snapshots[match n % 20 {
            0..=9 => 0,
            10..=16 => 1,
            _ => 2,
        }];
        snapshot.assets.push(asset(seed, n, snapshot));
    }
    for block in (0..assets / 20).step_by(5) {
        let phase = PHASES[block / 5 % PHASES.len()];
        let width = 1 + usize::from(mix(seed.wrapping_add(block as u64)).is_multiple_of(5));
        let first = block * 10 + 1;
        let source = &state.snapshots[0].assets[first..first + width];
        let first = block * 7 + 1;
        let destination = &state.snapshots[1].assets[first..first + width];
        state.receipts.push(TransferReceipt {
            id: id(500 + block),
            created_at: NOW,
            phase,
            intent: if phase == TransferPhase::Copied {
                TransferIntent::Copy
            } else {
                TransferIntent::Move
            },
            source: source.to_vec(),
            destination: destination.to_vec(),
            destination_provider: Provider::Immich,
            destination_scope: state.snapshots[1].scope.clone(),
            signatures: source.iter().map(signature).collect(),
        });
    }
    if assets >= 20 {
        assert!(journals(&mut state).is_ok(), "invalid synthetic journal");
    }
    state
}

#[must_use]
pub fn eligible(state: &SavedLibrary) -> Vec<LibrarySnapshot> {
    state.presentation_snapshots()
}

fn journals(state: &mut SavedLibrary) -> Result<(), String> {
    let apple = &state.snapshots[0].assets;
    let remote = &state.snapshots[1].assets;
    let settings = ConnectionSettings {
        address: "https://fixture.invalid".into(),
        allow_http: false,
        credential_id: id(1),
    };
    state.immich_connections.push(ImmichConnection {
        scope: "immich".into(),
        settings: settings.clone(),
        version: immich::Version {
            major: 3,
            minor: 3,
            patch: 3,
        },
    });
    state.connection = Some(settings);
    let mut amazon = amazon::Connection::provisional(&id(2))?;
    amazon.owner_id = id(3);
    amazon.root_id = id(4);
    amazon.scope = "amazon".into();
    state.amazon_connections.push(amazon.clone());
    state.amazon_connection = Some(amazon);
    let source = &apple[0];
    let sig = signature(source);
    state.amazon_uploads.push(amazon::UploadRecord {
        receipt_id: id(5),
        scope: "amazon".into(),
        name: source.name.clone(),
        signature: sig.clone(),
        md5: "a".repeat(32),
        node_id: None,
        verified: false,
    });
    state.pending_uploads.push(immich::PendingUpload {
        key: remote[0].key.clone(),
        source: source.clone(),
        resource: source.resources[0].clone(),
        signature: sig.clone(),
        live_id: None,
        phase: immich::UploadPhase::MetadataPending,
    });
    state.upload_intents.push(immich::UploadIntent {
        scope: "immich".into(),
        token: id(6),
        source: apple[2].clone(),
        resource: apple[2].resources[0].clone(),
        signature: signature(&apple[2]),
        live_id: None,
    });
    state.external_imports.push(import::ImportJournal {
        id: id(7),
        staging_operation: id(8),
        created_at: NOW,
        purpose: import::ImportPurpose::External,
        destination: Provider::Apple,
        destination_scope: "apple".into(),
        source_keys: vec![],
        phase: import::ImportPhase::Prepared,
        destination_keys: vec![],
        created: None,
        item: import::ImportItem {
            id: id(9),
            resources: vec![import::StagedResource {
                token: id(10),
                name: source.name.clone(),
                role: ResourceRole::Image,
                media_type: "image/heic".into(),
                sha256: sig.sha256,
                bytes: sig.bytes,
                content_identifier: None,
            }],
            metadata: import::ImportMetadata {
                captured_at: None,
                latitude: None,
                longitude: None,
                favorite: false,
            },
        },
    });
    pending_changes(state)?;
    live_history(state)
}

fn pending_changes(state: &mut SavedLibrary) -> Result<(), String> {
    let apple = &state.snapshots[0].assets;
    let remote = &state.snapshots[1].assets;
    let edit = metadata::MetadataEdit::Description {
        text: "fixture".into(),
    };
    state.metadata_operations.push(metadata::MetadataRecord {
        id: id(11),
        keys: vec![apple[4].key.clone()],
        edit: edit.clone(),
        member_edits: vec![edit],
        before: vec![metadata::MetadataWitness {
            asset: apple[4].clone(),
            values: metadata::MetadataValues {
                captured_at: apple[4].captured_at,
                time_zone: None,
                latitude: None,
                longitude: None,
                description: String::new(),
            },
        }],
        after: vec![],
        outcome: metadata::MetadataOutcome::SubmittedUnknown,
        restores: None,
        current: vec![],
    });
    state.protected_entries.push(PersistentProtectedEntry {
        id: id(12),
        key: apple[5].key.clone(),
    });
    state
        .apple_visibility_operations
        .push(av::AppleVisibilityOperation {
            id: id(13),
            scope: "apple".into(),
            action: av::VisibilityAction::Hide,
            outcome: av::VisibilityOutcome::Unknown,
            targets: vec![av::VisibilityTarget {
                key: apple[6].key.clone(),
                witness_digest: "a".repeat(64),
                observation: None,
            }],
        });
    state.pending_apple_trash.push(trash::AppleTrashOperation {
        id: id(14),
        scope: "apple".into(),
        assets: vec![apple[7].clone()],
        outcome: trash::AppleTrashOutcome::Unknown,
        visibility: None,
    });
    state.pending_trash.push(trash::TrashOperation {
        id: id(15),
        scope: "immich".into(),
        action: trash::TrashAction::Trash,
        assets: vec![trash::TrashIdentity {
            key: remote[2].key.clone(),
            name: remote[2].name.clone(),
            checksum: remote[2].resources[0].sha1.clone().unwrap_or_default(),
            media_type: "IMAGE".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            modified_at: "2026-01-01T00:00:00Z".into(),
            live_photo_video_id: None,
        }],
    });
    state.pending_edit_pastes.push(paste(&apple[8])?);
    Ok(())
}

fn paste(a: &StoredAsset) -> Result<editing::PendingEditPaste, String> {
    let dimensions = editing::PixelSize {
        width: 4032,
        height: 3024,
    };
    let mut transform = editing::ImageTransform::original(dimensions)?;
    transform.flip_horizontal = true;
    let adjustment = editing::GeometryAdjustment {
        dimensions,
        base: editing::AdjustmentBase::Original,
        transform,
    }
    .encode()?;
    Ok(editing::PendingEditPaste {
        key: a.key.clone(),
        name: a.name.clone(),
        initial_adjustment: None,
        before: TransferBundle {
            assets: vec![a.clone()],
            files: vec![TransferFile {
                resource: a.resources[0].clone(),
                signature: signature(a),
                path: String::new(),
            }],
        },
        plan: editing::ImageRenderPlan {
            dimensions,
            orientation: 1,
            transform,
            output_format: editing::RenderFormat::Heic,
            adjustment,
        },
    })
}

fn live_history(state: &mut SavedLibrary) -> Result<(), String> {
    use live::{Forward, Media, Placement};
    let a = &state.snapshots[1].assets[0];
    let motion = AssetKey {
        asset_id: id(20),
        ..a.key.clone()
    };
    let parent = live::Fact {
        key: a.key.clone(),
        owner_id: id(21),
        media: Media::Image,
        checksum: a.resources[0].sha1.clone().unwrap_or_default(),
        revision: a.revision.clone(),
        placement: Placement::Timeline,
        forward: Forward::Linked(motion.clone()),
        unstacked: true,
        offline: false,
        trashed: false,
    };
    let child = live::Fact {
        key: motion,
        media: Media::Video,
        placement: Placement::Hidden,
        forward: Forward::Unlinked,
        checksum: "c".repeat(40),
        ..parent.clone()
    };
    let legacy = iv::ImmichVisibilityOperation {
        kind: iv::ImmichVisibilityOperationKind::LockedTransition,
        id: id(22),
        scope: a.key.scope.clone(),
        key: a.key.clone(),
        witness_digest: iv::original_image_identity_digest(&a.key, &parent.checksum),
        from: iv::ImmichVisibility::Timeline,
        to: iv::ImmichVisibility::Locked,
        outcome: av::VisibilityOutcome::Applied,
        observation: Some(iv::ImmichVisibility::Locked),
        album_membership_observation: iv::AlbumMembershipObservation::NoAccessibleMemberships,
        selected_observation: None,
    };
    let graph = vec![
        live::ResourceObservation {
            fact: parent.clone(),
            albums: vec![],
        },
        live::ResourceObservation {
            fact: child.clone(),
            albums: vec![],
        },
    ];
    let mut record = live::LegacyReconciliation {
        format_version: 1,
        id: id(23),
        parent: a.key.clone(),
        legacy: vec![live::LegacyRef {
            operation_id: legacy.id.clone(),
            record_digest: live::legacy_record_digest(&legacy)?,
            acknowledged_observation: legacy.observation,
            acknowledged_albums: legacy.album_membership_observation,
            acknowledged_selected: None,
        }],
        confirmed_graph: graph.clone(),
        digest: String::new(),
    };
    record.digest = live::reconciliation_digest(&record)?;
    state.immich_visibility_operations.push(legacy);
    state.immich_live_legacy_reconciliations.push(record);
    live_batch(state, parent, child, graph)
}

fn live_batch(
    state: &mut SavedLibrary,
    parent: live::Fact,
    child: live::Fact,
    graph: Vec<live::ResourceObservation>,
) -> Result<(), String> {
    use live::{Placement, Role};
    let mut intent = live::Intent {
        encoding_version: 1,
        owner_id: parent.owner_id.clone(),
        scope: parent.key.scope.clone(),
        direction: live::Direction::Lock,
        selections: vec![live::Selection {
            id: id(24),
            parent: parent.key.clone(),
        }],
        resources: [parent, child]
            .into_iter()
            .enumerate()
            .map(|(i, initial)| live::Resource {
                id: id(25 + i),
                initial,
                initial_albums: vec![],
                destination: Placement::Locked,
                step_id: Some(id(27 + i)),
            })
            .collect(),
        edges: vec![live::Edge {
            id: id(29),
            selection_id: id(24),
            parent_resource: id(25),
            motion_resource: id(26),
        }],
        aliases: [Role::Parent, Role::Motion]
            .into_iter()
            .enumerate()
            .map(|(i, role)| live::Alias {
                id: id(30 + i),
                edge_id: id(29),
                role,
                resource_id: id(25 + i),
                destination: Placement::Locked,
            })
            .collect(),
        observed_additional_parents: vec![],
        shared_reference_limitations_acknowledged: true,
        dependencies: vec![live::Dependency {
            before: id(27),
            after: id(28),
        }],
        ordered_step_ids: vec![id(27), id(28)],
        supersedes: vec![],
        digest: String::new(),
    };
    intent.digest = live::intent_digest(&intent)?;
    let batch = live::Batch {
        format_version: 1,
        id: id(32),
        intent,
        steps: vec![
            live::Step {
                id: id(27),
                resource_id: id(25),
                outcome: live::Outcome::Unknown {
                    attempt_id: id(33),
                    accepted: None,
                },
            },
            live::Step {
                id: id(28),
                resource_id: id(26),
                outcome: live::Outcome::NotStarted,
            },
        ],
        latest_observations: vec![],
    };
    let mut closure = live::UnstartedClosure {
        format_version: 1,
        id: id(34),
        references: vec![live::StepRef {
            batch_id: batch.id.clone(),
            step_id: id(28),
            intent_digest: batch.intent.digest.clone(),
            retired_outcomes_digest: live::retired_outcomes_digest(&batch)?,
        }],
        current_graph: graph,
        digest: String::new(),
    };
    closure.digest = live::closure_digest(&closure)?;
    state.immich_live_operations.push(batch);
    state.immich_live_unstarted_closures.push(closure);
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Mutation {
    Insert(StoredAsset),
    Delete(AssetKey),
    Checksum(AssetKey, String),
    ReceiptPhase(String, TransferPhase),
    Stack(AssetKey, AssetKey, String),
    Name(AssetKey, String),
    Date(AssetKey, f64),
    FenceOn(PersistentProtectedEntry),
    FenceOff(AssetKey),
    InsertSharing(StoredAsset),
}

fn member<'a>(state: &'a mut SavedLibrary, key: &AssetKey) -> Option<&'a mut StoredAsset> {
    state
        .snapshots
        .iter_mut()
        .flat_map(|s| &mut s.assets)
        .find(|a| a.key == *key)
}

impl Mutation {
    /// Events are replayed in order against the starting catalog.
    pub fn apply(&self, state: &mut SavedLibrary) -> Option<()> {
        match self {
            Self::Insert(a) | Self::InsertSharing(a) => {
                if member(state, &a.key).is_some() {
                    return None;
                }
                state
                    .snapshots
                    .iter_mut()
                    .find(|s| s.provider == a.key.provider && s.scope == a.key.scope)?
                    .assets
                    .push(a.clone());
            }
            Self::Delete(key) => {
                let s = state
                    .snapshots
                    .iter_mut()
                    .find(|s| s.provider == key.provider && s.scope == key.scope)?;
                let n = s.assets.iter().position(|a| a.key == *key)?;
                s.assets.swap_remove(n);
            }
            Self::Checksum(key, hash) => {
                member(state, key)?.resources.first_mut()?.sha1 = Some(hash.clone());
            }
            Self::ReceiptPhase(id, phase) => {
                state.receipts.iter_mut().find(|r| r.id == *id)?.phase = *phase;
            }
            Self::Stack(first, second, id) => {
                if first == second
                    || first.provider != Provider::Immich
                    || second.provider != Provider::Immich
                    || first.scope != second.scope
                    || member(state, second).is_none()
                {
                    return None;
                }
                for key in [first, second] {
                    let a = member(state, key)?;
                    a.immich_stack = ImmichStackState::Stacked;
                    a.immich_stack_membership = Some(ImmichStackMembership {
                        id: id.clone(),
                        primary_asset_id: first.asset_id.clone(),
                        asset_count: 2,
                    });
                }
            }
            Self::Name(key, name) => {
                let a = member(state, key)?;
                a.resources.first_mut()?.name.clone_from(name);
                a.name.clone_from(name);
            }
            Self::Date(key, date) => member(state, key)?.captured_at = Some(*date),
            Self::FenceOn(entry) => state.protected_entries.push(entry.clone()),
            Self::FenceOff(key) => state.protected_entries.retain(|e| e.key != *key),
        }
        Some(())
    }
}

#[must_use]
pub fn mutations(seed: u64, library: &SavedLibrary, count: usize) -> Vec<Mutation> {
    let mut state = library.clone();
    let mut events = Vec::with_capacity(count);
    let mut random = seed;
    let mut pick = |len: usize| {
        random = mix(random.wrapping_add(0x9e37_79b9_7f4a_7c15));
        usize::try_from(random % len.max(1) as u64).unwrap_or_default()
    };
    for step in 0..count {
        let apple = &state.snapshots[0];
        let remote = &state.snapshots[1];
        let a = apple.assets.get(pick(apple.assets.len()));
        let new_id = id(1_000_000_000 + step);
        let insert = || {
            let mut fresh = asset(
                seed,
                20 * (step + library.snapshots[0].assets.len() + 1),
                apple,
            );
            fresh.key.asset_id.clone_from(&new_id);
            fresh.resources[0].id.clone_from(&new_id);
            fresh.resources[0].sha1 = Some(format!("ff{step:038x}"));
            fresh.name = format!("new-{step}.HEIC");
            fresh.resources[0].name.clone_from(&fresh.name);
            Mutation::Insert(fresh)
        };
        let event = match (pick(10), a) {
            (0, Some(a)) => Mutation::Delete(a.key.clone()),
            (1, Some(a)) => Mutation::Checksum(
                a.key.clone(),
                format!("{:040x}", mix(seed.wrapping_add(step as u64))),
            ),
            (2, _) if !state.receipts.is_empty() => {
                let r = &state.receipts[pick(state.receipts.len())];
                Mutation::ReceiptPhase(
                    r.id.clone(),
                    if r.phase == TransferPhase::Copying {
                        TransferPhase::Copied
                    } else {
                        TransferPhase::Copying
                    },
                )
            }
            (3, _) if remote.assets.len() > 1 => {
                let i = pick(remote.assets.len());
                let j = (i + 1 + pick(remote.assets.len() - 1)) % remote.assets.len();
                Mutation::Stack(
                    remote.assets[i].key.clone(),
                    remote.assets[j].key.clone(),
                    new_id,
                )
            }
            (4, Some(a)) => Mutation::Name(a.key.clone(), format!("renamed-{step}.HEIC")),
            (5, Some(a)) => Mutation::Date(a.key.clone(), a.captured_at.unwrap_or(NOW) + 1.),
            (6, Some(a)) if !state.protected_entries.iter().any(|e| e.key == a.key) => {
                Mutation::FenceOn(PersistentProtectedEntry {
                    id: new_id,
                    key: a.key.clone(),
                })
            }
            (7, _) if !state.protected_entries.is_empty() => Mutation::FenceOff(
                state.protected_entries[pick(state.protected_entries.len())]
                    .key
                    .clone(),
            ),
            (8, _) if !remote.assets.is_empty() => {
                let first = usize::from(remote.assets.len() >= 7);
                let mut shared = remote.assets[first + pick(remote.assets.len() - first)].clone();
                shared.key.asset_id.clone_from(&new_id);
                shared.resources[0].id = new_id;
                shared.immich_stack = ImmichStackState::Unstacked;
                shared.immich_stack_membership = None;
                Mutation::InsertSharing(shared)
            }
            _ => insert(),
        };
        assert!(event.apply(&mut state).is_some());
        events.push(event);
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeSet, HashSet};

    #[test]
    fn seed_reproduces_catalog_and_events() -> serde_json::Result<()> {
        let state = generate(246, 500);
        let bytes = serde_json::to_vec(&state)?;
        assert_eq!(bytes, serde_json::to_vec(&generate(246, 500))?);
        assert_ne!(bytes, serde_json::to_vec(&generate(247, 500))?);
        let script = |seed| serde_json::to_vec(&mutations(seed, &state, 200));
        assert_eq!(script(246)?, script(246)?);
        assert_ne!(script(246)?, script(247)?);
        assert!(
            PHASES
                .iter()
                .all(|phase| state.receipts.iter().any(|r| r.phase == *phase))
        );
        assert!(
            state.snapshots[1]
                .assets
                .iter()
                .any(|a| a.immich_stack_membership.is_some())
        );
        Ok(())
    }

    #[test]
    fn every_event_preserves_a_readable_unique_inventory() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut state = generate(246, 100);
        let events = mutations(246, &state, 200);
        let script: Vec<Mutation> = serde_json::from_slice(&serde_json::to_vec(&events)?)?;
        let mut kinds = HashSet::new();
        for event in script {
            kinds.insert(std::mem::discriminant(&event));
            let before = serde_json::to_vec(&state)?;
            event.apply(&mut state).ok_or("event unavailable")?;
            let after = serde_json::to_vec(&state)?;
            assert_ne!(before, after);
            state = crate::workflow::migrate(serde_json::from_slice(&after)?)?;
            assert_eq!(after, serde_json::to_vec(&state)?);
            let mut keys = BTreeSet::new();
            for snapshot in &state.snapshots {
                for a in &snapshot.assets {
                    assert!(snapshot.gallery_includes(a) && keys.insert(&a.key));
                    assert_eq!(a.name, a.resources[0].name);
                    assert!(a.resources[0].sha1.is_none() || a.fingerprints_complete());
                }
            }
        }
        assert_eq!(kinds.len(), 10);
        Ok(())
    }
}
