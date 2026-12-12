#[path = "immich_visibility/readback.rs"]
pub(crate) mod readback;
use super::{
    AlbumMembershipObservation, AssetKey, ImmichVisibility, ImmichVisibilityOperation,
    PreparedVisibility, SAFE_ERROR, VisibilityCompletion, VisibilityFacts, validate_operation,
};
async fn fresh(
    ctx: &crate::app::Context,
    capability: &crate::immich_archive::VisibilityAuthority,
    key: &AssetKey,
) -> Result<VisibilityFacts, String> {
    capability
        .status(ctx)
        .await
        .map_err(|_| SAFE_ERROR.to_owned())?;
    let value = capability
        .json(ctx, &format!("assets/{}", key.asset_id), "GET", None)
        .await
        .map_err(|_| SAFE_ERROR.to_owned())?;
    let result = capability.facts(&value)?;
    if result.key != *key {
        return Err(SAFE_ERROR.into());
    }
    Ok(result)
}
async fn fresh_value(
    ctx: &crate::app::Context,
    capability: &crate::immich_archive::VisibilityAuthority,
    key: &AssetKey,
) -> Result<serde_json::Value, String> {
    capability
        .status(ctx)
        .await
        .map_err(|_| SAFE_ERROR.to_owned())?;
    let value = capability
        .json(ctx, &format!("assets/{}", key.asset_id), "GET", None)
        .await
        .map_err(|_| SAFE_ERROR.to_owned())?;
    capability
        .status(ctx)
        .await
        .map_err(|_| SAFE_ERROR.to_owned())?;
    Ok(value)
}
pub(crate) async fn prepare(
    ctx: &crate::app::Context,
    capability: crate::immich_archive::VisibilityAuthority,
    key: AssetKey,
    to: ImmichVisibility,
    id: String,
) -> Result<PreparedVisibility, String> {
    capability.verify_write_contract(ctx).await?;
    let first = fresh(ctx, &capability, &key).await?;
    let operation = ImmichVisibilityOperation {
        kind: capability.kind(),
        id,
        scope: key.scope.clone(),
        key,
        witness_digest: first.witness.clone(),
        from: first.visibility,
        to,
        outcome: crate::apple_visibility::VisibilityOutcome::Unknown,
        observation: None,
        album_membership_observation: AlbumMembershipObservation::NotChecked,
        selected_observation: None,
    };
    validate_operation(&operation)?;
    let capability = capability.bind(&operation, &first.revision)?;
    let confirmed = capability.confirm(ctx, &operation).await?;
    if !confirmed {
        return Err("変更をキャンセルしました。".into());
    }
    let second = fresh(ctx, &capability, &operation.key).await?;
    if first.witness != second.witness
        || first.revision != second.revision
        || first.visibility != second.visibility
    {
        return Err(SAFE_ERROR.into());
    }
    Ok(PreparedVisibility {
        capability,
        operation,
        revision: second.revision,
    })
}
pub(crate) struct Journal {
    catalog: std::sync::Arc<suwop_catalog::Catalog>,
    revisions: crate::journal_store::Revisions,
}
impl Journal {
    pub(crate) fn open(
        model: &crate::app::Model,
        key: &AssetKey,
    ) -> Result<(Self, crate::app::SavedLibrary), suwop_catalog::StoreError> {
        let mut revisions = crate::journal_store::Revisions::default();
        let immich_visibility_operations = model
            .catalog
            .read(|tx| revisions.select(tx, |o: &ImmichVisibilityOperation| o.key == *key))?;
        Ok((
            Self {
                catalog: model.catalog.clone(),
                revisions,
            },
            crate::app::SavedLibrary {
                immich_visibility_operations,
                ..crate::app::SavedLibrary::default()
            },
        ))
    }
}
fn persist(
    journal: &mut Journal,
    before: &crate::app::SavedLibrary,
    desired: &crate::app::SavedLibrary,
    capability: &crate::immich_archive::VisibilityAuthority,
) -> (
    crate::app::SavedLibrary,
    bool,
    bool,
    Option<Box<crate::immich_archive::RecoveryProof>>,
) {
    use suwop_catalog::stage::JournalChange;
    let mut changes = Vec::new();
    for row in &desired.immich_visibility_operations {
        let prior = before
            .immich_visibility_operations
            .iter()
            .find(|r| r.id == row.id);
        if prior.is_some_and(|r| serde_json::to_value(r).ok() == serde_json::to_value(row).ok()) {
            continue;
        }
        let revision = journal.revisions.get(row);
        if prior.is_some() != revision.is_some() {
            return (before.clone(), true, false, None);
        }
        changes.push(if prior.is_none() {
            JournalChange::Stage(row, None)
        } else {
            JournalChange::Result(row, revision)
        });
    }
    if let Err(e) = journal.revisions.batch(&journal.catalog, &changes) {
        let uncertain = matches!(e, suwop_catalog::CommitError::Unknown(_));
        let proof = (uncertain
            && capability.kind() == super::ImmichVisibilityOperationKind::OrdinaryArchive)
            .then(|| {
                Box::new(crate::immich_archive::RecoveryProof {
                    scope: capability.scope().into(),
                    rows: changes
                        .iter()
                        .filter_map(|change| match *change {
                            JournalChange::Stage(row, revision)
                            | JournalChange::Result(row, revision) => Some((revision, row.clone())),
                            JournalChange::Remove(..) => None,
                        })
                        .collect(),
                })
            });
        return (before.clone(), uncertain, false, proof);
    }
    (desired.clone(), false, true, None)
}
pub(crate) fn invalidate_remote(state: &mut crate::app::SavedLibrary) {
    for snapshot in &mut state.snapshots {
        if snapshot.provider == crate::domain::Provider::Immich {
            snapshot.access = crate::domain::ScanAccess::Unavailable;
        }
    }
    for snapshot in &mut state.albums {
        if snapshot.provider == crate::domain::Provider::Immich {
            snapshot.access = crate::domain::ScanAccess::Unavailable;
        }
    }
}
fn observe(
    state: &mut crate::app::SavedLibrary,
    facts: &VisibilityFacts,
    kind: super::ImmichVisibilityOperationKind,
) {
    for operation in &mut state.immich_visibility_operations {
        if operation.key == facts.key
            && operation.witness_digest == facts.witness
            && operation.kind == kind
        {
            operation.observation = Some(facts.visibility);
            // Only a newer full original-policy proof supersedes fallback evidence.
            operation.selected_observation = None;
        }
    }
    if facts.visibility != ImmichVisibility::Locked {
        invalidate_remote(state);
    }
}
pub(crate) async fn inspect(
    mut journal: Journal,
    ctx: &crate::app::Context,
    before: crate::app::SavedLibrary,
    capability: crate::immich_archive::VisibilityAuthority,
    operation: ImmichVisibilityOperation,
) -> VisibilityCompletion {
    let Ok(value) = fresh_value(ctx, &capability, &operation.key).await else {
        return VisibilityCompletion {
            selected_projection: None,
            recovery_proof: None,
            projection: None,
            state: before,
            uncertain: false,
            status: SAFE_ERROR.into(),
        };
    };
    let facts = match capability.facts(&value) {
        Ok(facts) if facts.witness == operation.witness_digest => facts,
        _ => return inspect_selected(journal, before, capability, operation, &value),
    };
    let mut desired = before.clone();
    observe(&mut desired, &facts, capability.kind());
    let (state, uncertain, committed, recovery_proof) =
        persist(&mut journal, &before, &desired, &capability);
    VisibilityCompletion {
        selected_projection: None,
        recovery_proof,
        projection: if committed && !uncertain {
            capability.projection(operation.id, facts)
        } else {
            None
        },
        state,
        uncertain,
        status: if committed {
            "現在の状態を保存しました。写真一覧を更新してください。"
        } else {
            "確認した状態を保存できませんでした。再送せず保存状態を確認してください。"
        }
        .into(),
    }
}
fn inspect_selected(
    mut journal: Journal,
    before: crate::app::SavedLibrary,
    capability: crate::immich_archive::VisibilityAuthority,
    operation: ImmichVisibilityOperation,
    value: &serde_json::Value,
) -> VisibilityCompletion {
    let Ok(facts) = super::selected_facts(value, &operation, capability.owner()) else {
        return VisibilityCompletion {
            selected_projection: None,
            recovery_proof: None,
            projection: None,
            state: before,
            uncertain: false,
            status: SAFE_ERROR.into(),
        };
    };
    let mut desired = before.clone();
    let Some(record) = desired
        .immich_visibility_operations
        .iter_mut()
        .find(|o| o.id == operation.id)
    else {
        return VisibilityCompletion {
            selected_projection: None,
            recovery_proof: None,
            projection: None,
            state: before,
            uncertain: false,
            status: SAFE_ERROR.into(),
        };
    };
    record.selected_observation = Some(facts.observation.clone());
    let (state, uncertain, committed, recovery_proof) =
        persist(&mut journal, &before, &desired, &capability);
    let status = if committed {
        "選択した項目の現在の状態を保存しました。構成が変わっているため、表示先の変更と通常の一覧表示は引き続き利用できません。"
    } else {
        "確認した状態を保存できませんでした。変更は再送しないでください。"
    }.into();
    VisibilityCompletion {
        selected_projection: if committed && !uncertain {
            capability.selected_projection(operation.id, facts)
        } else {
            None
        },
        recovery_proof,
        projection: None,
        state,
        uncertain,
        status,
    }
}
pub(crate) async fn apply_quiesced(
    journal: Journal,
    ctx: &crate::app::Context,
    before: crate::app::SavedLibrary,
    prepared: PreparedVisibility,
    pending: Option<crate::immich_locked::video::ImmichLockedVideoPending>,
    live_pending: Option<crate::immich_locked::live::ImmichLockedLivePending>,
) -> VisibilityCompletion {
    // Preserve the existing VIDEO policy. Live pairs additionally consume M in
    // nonlocked placements, so their exact-key barrier applies to EVERY write.
    let video_quiet: Result<(), String> =
        if prepared.operation.kind == super::ImmichVisibilityOperationKind::LockedTransition {
            crate::app::io(
                ctx,
                crate::app::ShellOperation::QuiesceImmichLockedMedia {
                    owner: crate::immich_locked::media::LockedMediaQuiescence::Video { pending },
                    key: prepared.operation.key.clone(),
                },
            )
            .await
        } else {
            Ok(())
        };
    let live_quiet: Result<(), String> =
        if video_quiet.is_ok() && prepared.capability.valid().is_ok() {
            crate::app::io(
                ctx,
                crate::app::ShellOperation::QuiesceImmichLockedMedia {
                    owner: crate::immich_locked::media::LockedMediaQuiescence::Live {
                        pending: live_pending,
                    },
                    key: prepared.operation.key.clone(),
                },
            )
            .await
        } else {
            Err("停止を確認できません".into())
        };
    if video_quiet.is_err() || live_quiet.is_err() || prepared.capability.valid().is_err() {
        return VisibilityCompletion {
            selected_projection: None,
            projection: None,
            recovery_proof: None,
            state: before,
            uncertain: false,
            status: "選択した項目の停止を確認できませんでした。変更は開始されませんでした。".into(),
        };
    }
    apply(journal, ctx, before, prepared).await
}
pub(crate) async fn apply(
    mut journal: Journal,
    ctx: &crate::app::Context,
    before: crate::app::SavedLibrary,
    prepared: PreparedVisibility,
) -> VisibilityCompletion {
    use crate::apple_visibility::VisibilityOutcome;
    let mut desired = before.clone();
    desired
        .immich_visibility_operations
        .push(prepared.operation.clone());
    let (durable, uncertain, committed, recovery_proof) =
        persist(&mut journal, &before, &desired, &prepared.capability);
    if !committed {
        return VisibilityCompletion {
            selected_projection: None,
            projection: None,
            recovery_proof,
            state: durable,
            uncertain,
            status: SAFE_ERROR.into(),
        };
    }
    let capability = prepared.capability;
    let mut desired = durable.clone();
    let mut verified = None;
    let response = if fresh(ctx, &capability, &prepared.operation.key)
        .await
        .is_ok_and(|facts| {
            facts.witness == prepared.operation.witness_digest
                && facts.revision == prepared.revision
                && facts.visibility == prepared.operation.from
        })
        && capability.verify_write_contract(ctx).await.is_ok()
    {
        capability.mutate_visibility(ctx, &prepared.operation).await
    } else {
        if let Some(operation) = desired.immich_visibility_operations.last_mut() {
            operation.outcome = VisibilityOutcome::NotApplied;
        }
        let (state, uncertain, _, recovery_proof) =
            persist(&mut journal, &durable, &desired, &capability);
        return VisibilityCompletion {
            selected_projection: None,
            projection: None,
            recovery_proof,
            state,
            uncertain,
            status: "変更は開始されませんでした。".into(),
        };
    };
    if let Ok(facts) = fresh(ctx, &capability, &prepared.operation.key).await
        && facts.witness == prepared.operation.witness_digest
    {
        if response.is_ok()
            && facts.visibility == prepared.operation.to
            && let Some(operation) = desired.immich_visibility_operations.last_mut()
        {
            operation.outcome = VisibilityOutcome::Applied;
        }
        if response.is_ok() && facts.visibility == prepared.operation.to {
            observe(&mut desired, &facts, capability.kind());
            verified = Some(facts);
        }
        if prepared.operation.to == ImmichVisibility::Locked
            && let Ok(serde_json::Value::Array(albums)) = capability
                .json(
                    ctx,
                    &format!("albums?assetId={}", prepared.operation.key.asset_id),
                    "GET",
                    None,
                )
                .await
            && let Some(operation) = desired.immich_visibility_operations.last_mut()
        {
            operation.album_membership_observation = if albums.is_empty() {
                AlbumMembershipObservation::NoAccessibleMemberships
            } else {
                AlbumMembershipObservation::AccessibleMembershipsRemain
            };
        }
    }
    let (state, uncertain, committed, recovery_proof) =
        persist(&mut journal, &durable, &desired, &capability);
    VisibilityCompletion {
        selected_projection: None,
        recovery_proof,
        projection: if committed && !uncertain {
            verified.and_then(|facts| capability.projection(prepared.operation.id, facts))
        } else {
            None
        },
        state,
        uncertain,
        status: if committed {
            "変更結果を記録しました。現在の状態を確認してください。"
        } else {
            "変更結果を保存できませんでした。再送せず保存状態を確認してください。"
        }
        .into(),
    }
}
