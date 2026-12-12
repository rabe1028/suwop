//! App-local exact-key protection. Grants and native staging permits are ephemeral.
use crate::{
    app::{Effect, Event, Gate, Model, PersistenceUncertainty, SavedLibrary, ShellOperation, io},
    domain::{AppleVisibility, AssetKey, Provider, ScanAccess, StoredAsset},
    staged_image::{
        self, ProtectedImageAuthority, StagedImageAuthority, StagedImageAuthorityKind,
        StagedImageReleaseScope, StagedImageResult, StagedImageTicket, Store,
    },
};
use crux_core::Command;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct PersistentProtectedEntry {
    pub id: String,
    pub key: AssetKey,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ProtectedPurpose {
    View,
    Protect,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ProtectedAuthOutcome {
    Success,
    Cancelled,
    Unavailable,
    Failed,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ProtectionScenePhase {
    #[default]
    Background,
    Active,
    Inactive,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProtectedChallenge {
    #[serde(rename = "challengeID")]
    pub challenge_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub purpose: ProtectedPurpose,
    pub scope: String,
    pub generation: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProtectedAuthResult {
    #[serde(rename = "challengeID")]
    pub challenge_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub scope: String,
    pub outcome: ProtectedAuthOutcome,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ProtectedImageKind {
    Thumbnail,
    Preview,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProtectedImageAccess {
    #[serde(rename = "requestID")]
    pub request_id: String,
    #[serde(rename = "entryID")]
    pub entry_id: String,
    #[serde(rename = "grantID")]
    pub grant_id: String,
    #[serde(rename = "stagedID")]
    pub staged_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub generation: u64,
    pub kind: ProtectedImageKind,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProtectedEntryView {
    pub id: String,
    pub asset: Option<StoredAsset>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ProtectedViewState {
    #[default]
    Locked,
    Authenticating,
    Open,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ProtectedView {
    pub state: ProtectedViewState,
    pub generation: u64,
    pub persistence_uncertain: bool,
    pub can_recover: bool,
    #[serde(rename = "grantID", skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
    #[serde(rename = "sceneID", skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<ProtectedPurpose>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entries: Option<Vec<ProtectedEntryView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ProtectedImageAccess>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
#[derive(Debug, Default)]
enum Elevation {
    #[default]
    Idle,
    Authenticating(ProtectedChallenge),
    AuthenticatedWhileInactive(ProtectedChallenge),
    Granted(ProtectedChallenge),
}

impl Elevation {
    fn as_ref(&self) -> Option<&ProtectedChallenge> {
        match self {
            Self::Granted(grant) => Some(grant),
            Self::Idle | Self::Authenticating(_) | Self::AuthenticatedWhileInactive(_) => None,
        }
    }

    fn pending_challenge(&self) -> Option<&ProtectedChallenge> {
        match self {
            Self::Authenticating(challenge) | Self::AuthenticatedWhileInactive(challenge) => {
                Some(challenge)
            }
            Self::Idle | Self::Granted(_) => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct ProtectionModel {
    pub generation: Arc<AtomicU64>,
    pub scene_id: Option<String>,
    pub phase: ProtectionScenePhase,
    grant: Elevation,
    pub image: Option<ProtectedImageAccess>,
    pub pending_image: Option<StagedImageTicket>,
    pub denied: crate::journal_store::SessionFences,
    pub used_ids: suwop_catalog::session::Rows,
    pub error: Option<String>,
}

pub fn validate_membership(state: &SavedLibrary) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for entry in &state.protected_entries {
        crate::apple_visibility::valid_operation_id(&entry.id)?;
        if entry.key.scope.is_empty()
            || entry.key.asset_id.is_empty()
            || !ids.insert(&entry.id)
            || !keys.insert(&entry.key)
        {
            return Err("保護する写真の記録が不正です。".into());
        }
    }
    Ok(())
}
/// Every persisted connection reference, including the active selection.
/// Contains opaque credential IDs only, never Keychain secrets. A server
/// version is observed state, not identity.
pub(crate) fn connection_identity(state: &SavedLibrary) -> serde_json::Value {
    let immich: Vec<_> = state
        .immich_connections
        .iter()
        .map(|c| (&c.scope, &c.settings))
        .collect();
    serde_json::json!({
        "apple": state.apple_scope,
        "immichActive": state.connection,
        "immichRoster": immich,
        "amazonActive": state.amazon_connection,
        "amazonRoster": state.amazon_connections,
    })
}

fn scope(model: &Model) -> String {
    serde_json::to_string(&(
        connection_identity(&model.roster()),
        model.session.as_ref().map(|s| &s.scope),
    ))
    .unwrap_or_default()
}
fn generation(model: &Model) -> u64 {
    model.protection.generation.load(Ordering::Relaxed)
}
fn current_grant(model: &Model, id: &str, purpose: ProtectedPurpose) -> bool {
    model.protection.phase == ProtectionScenePhase::Active
        && model.protection.grant.as_ref().is_some_and(|g| {
            g.challenge_id == id
                && g.purpose == purpose
                && g.scope == scope(model)
                && g.generation == generation(model)
                && Some(&g.scene_id) == model.protection.scene_id.as_ref()
        })
}
fn current_asset(model: &Model, key: &AssetKey) -> Option<StoredAsset> {
    let current = match key.provider {
        Provider::Apple => key.scope == model.roster().apple_scope,
        Provider::Immich => model.session.as_ref().is_some_and(|s| s.scope == key.scope),
        Provider::Amazon => false,
    };
    if !current || model.access.access(key.provider, &key.scope) == ScanAccess::Unavailable {
        return None;
    }
    model
        .catalog
        .read(|tx| {
            use suwop_catalog::fences::FenceKind::{AppleVisibility, ImmichVisibility, LiveHeld};
            if tx
                .fences(std::slice::from_ref(key))?
                .iter()
                .any(|(_, k)| matches!(k, LiveHeld | AppleVisibility | ImmichVisibility))
            {
                return Ok(None);
            }
            Ok(tx.asset(key)?.filter(StoredAsset::content_visible))
        })
        .ok()
        .flatten()
}
pub(crate) fn ordinary_state_view(model: &Model) -> std::borrow::Cow<'_, SavedLibrary> {
    // Most snapshots have no pending denial. Borrow the canonical state rather
    // than copying every asset for each read-only projection.
    let mut state = std::borrow::Cow::Borrowed(&model.state);
    if let Some(snapshot) = model.current_apple_scan_preview() {
        let snapshots = &mut state.to_mut().snapshots;
        snapshots.retain(|existing| existing.provider != Provider::Apple);
        snapshots.push(snapshot.clone());
    }
    for key in model
        .protection
        .denied
        .keys()
        .iter()
        .chain(&model.immich_visibility.denied.keys())
        .chain(&model.live_placement.held.keys())
        .chain(
            &model
                .catalog
                .read(|tx| tx.session_keys(suwop_catalog::fences::FenceKind::MetadataIntentHold))
                .unwrap_or_default(),
        )
    {
        if !state.protected_entries.iter().any(|e| e.key == *key) {
            state
                .to_mut()
                .protected_entries
                .push(PersistentProtectedEntry {
                    id: entry_id("pending-denial", key),
                    key: key.clone(),
                });
        }
    }
    state
}
#[must_use]
pub fn view(model: &Model) -> ProtectedView {
    let uncertain = model
        .write_gate()
        .is_uncertain(PersistenceUncertainty::ProtectionMembership);
    let mut result = ProtectedView {
        generation: generation(model),
        persistence_uncertain: uncertain,
        can_recover: uncertain
            && !model.write_gate().blocks(Gate::ProtectionRecovery)
            && !model.busy
            && model
                .protection
                .grant
                .as_ref()
                .is_some_and(|grant| current_grant(model, &grant.challenge_id, grant.purpose)),
        error: model.protection.error.clone(),
        ..ProtectedView::default()
    };
    if model.protection.grant.pending_challenge().is_some() {
        result.state = ProtectedViewState::Authenticating;
    }
    if let Some(grant) = model.protection.grant.as_ref()
        && current_grant(model, &grant.challenge_id, grant.purpose)
    {
        result.state = ProtectedViewState::Open;
        result.grant_id = Some(grant.challenge_id.clone());
        result.scene_id = Some(grant.scene_id.clone());
        result.purpose = Some(grant.purpose);
        if grant.purpose == ProtectedPurpose::View {
            result.entries = Some(
                model
                    .recent::<PersistentProtectedEntry>()
                    .iter()
                    .map(|entry| ProtectedEntryView {
                        id: entry.id.clone(),
                        asset: current_asset(model, &entry.key),
                    })
                    .collect(),
            );
            result.image = model.protection.image.clone().filter(|image| {
                model
                    .protection
                    .pending_image
                    .as_ref()
                    .is_some_and(|ticket| {
                        ticket.request_id == image.request_id && ticket_matches(model, ticket)
                    })
            });
        }
    }
    result
}
fn lock(model: &mut Model) -> Command<crate::app::Effect, Event> {
    let grant = match std::mem::take(&mut model.protection.grant) {
        Elevation::Granted(grant) => Some(grant.challenge_id),
        Elevation::Idle
        | Elevation::Authenticating(_)
        | Elevation::AuthenticatedWhileInactive(_) => None,
    };
    model.protection.image = None;
    model.protection.pending_image = None;
    model.protection.generation.fetch_add(1, Ordering::Relaxed);
    release_all(grant)
}
fn release_all(grant_id: Option<String>) -> Command<Effect, Event> {
    Command::new(move |ctx| async move {
        staged_image::release_all(&ctx, StagedImageReleaseScope::Protected { grant_id }).await;
    })
}
fn accept_auth(model: &mut Model) -> Command<crate::app::Effect, Event> {
    model.protection.grant = match std::mem::take(&mut model.protection.grant) {
        Elevation::Authenticating(mut challenge)
        | Elevation::AuthenticatedWhileInactive(mut challenge) => {
            challenge.generation = generation(model);
            Elevation::Granted(challenge)
        }
        current @ (Elevation::Idle | Elevation::Granted(_)) => current,
    };
    Command::done()
}

pub fn update(event: Event, model: &mut Model) -> Option<Command<crate::app::Effect, Event>> {
    let command = match event {
        Event::LockProtectedAccess => lock(model),
        Event::SceneChanged {
            subsystem: crate::app::SceneSubsystem::Protected,
            scene_id,
            phase,
        } => scene_changed(model, scene_id, phase),

        Event::BeginProtectedAccess {
            challenge_id,
            scene_id,
            purpose,
        } => begin_auth(model, challenge_id, scene_id, purpose),

        Event::ProtectedAuthCompleted { challenge, result } => {
            auth_completed(model, &challenge, result.as_ref())
        }

        Event::ProtectPhotos {
            keys,
            operation_id,
            grant_id,
        } => mutate(model, keys, None, &operation_id, &grant_id),
        Event::UnprotectPhotos {
            ids,
            operation_id,
            grant_id,
        } => mutate(model, vec![], Some(ids), &operation_id, &grant_id),
        Event::ProtectedPersisted {
            state,
            keys,
            outcome,
        } => persisted(model, state, keys, outcome),

        Event::ReconcileProtectedState { grant_id } => reconcile_durable(model, &grant_id),
        Event::ProtectedReconciled { state } => {
            model.busy = false;
            if state.is_some() && model.access.revoke(&model.catalog, None).is_ok() {
                for snapshot in &mut model.state.snapshots {
                    snapshot.access = ScanAccess::Unavailable;
                }
                for snapshot in &mut model.state.albums {
                    snapshot.access = ScanAccess::Unavailable;
                }
                model.protection.denied.clear();
                model
                    .set_persistence_uncertain(PersistenceUncertainty::ProtectionMembership, false);
                model.protection.error = None;
                reconcile(model)
            } else {
                model.protection.error =
                    Some("保護の保存状態を確認できません。変更は開始しません。".into());
                Command::done()
            }
        }
        Event::RequestProtectedImage {
            entry_id,
            grant_id,
            request_id,
            kind,
        } => request_image(model, &entry_id, &grant_id, &request_id, kind),
        _ => return None,
    };
    Some(command)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectedPersistOutcome {
    Applied,
    NotApplied,
    Unknown,
}

fn entry_id(operation: &str, key: &AssetKey) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("{operation}|{}", key.id()).as_bytes());
    let hex = crate::domain::hex(&digest[..16]);
    format!(
        "{}-{}-4{}-8{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}
fn mutate(
    model: &mut Model,
    keys: Vec<AssetKey>,
    ids: Option<Vec<String>>,
    operation: &str,
    grant: &str,
) -> Command<crate::app::Effect, Event> {
    let purpose = ids
        .as_ref()
        .map_or(ProtectedPurpose::Protect, |_| ProtectedPurpose::View);
    if model.busy
        || model.write_gate().blocks(Gate::ProtectionMutation)
        || !current_grant(model, grant, purpose)
        || crate::apple_visibility::valid_operation_id(operation).is_err()
        || !model.protection.used_ids.insert(operation.into())
    {
        model.protection.error = Some("保護の変更には現在の認証が必要です。".into());
        return Command::done();
    }
    let catalog = model.catalog.clone();
    let mut revisions = crate::journal_store::Revisions::default();
    let Ok(entries) = catalog.read(|tx| {
        ids.iter()
            .flatten()
            .map(|id| {
                let row = tx
                    .journal::<PersistentProtectedEntry>(id)?
                    .ok_or(suwop_catalog::StoreError::Invalid)?;
                revisions.record(&row.value, row.rev);
                Ok(row.value)
            })
            .collect::<Result<Vec<_>, _>>()
    }) else {
        model.protection.error = Some(crate::journal_store::ERROR.into());
        return Command::done();
    };
    let before = SavedLibrary {
        protected_entries: entries,
        ..Default::default()
    };
    let mut changed = before.clone();
    let affected = if let Some(ids) = ids {
        if ids.is_empty() || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
            model.protection.error = Some("保護する写真を確認してください。".into());
            return Command::done();
        }
        let selected = ids
            .iter()
            .filter_map(|id| before.protected_entries.iter().find(|e| e.id == *id))
            .collect::<Vec<_>>();
        if selected.len() != ids.len() {
            model.protection.error = Some("保護する写真を確認できません。".into());
            return Command::done();
        }
        let affected = selected.iter().map(|e| e.key.clone()).collect::<Vec<_>>();
        changed.protected_entries.retain(|e| !ids.contains(&e.id));
        affected
    } else {
        if keys.is_empty()
            || keys.iter().collect::<BTreeSet<_>>().len() != keys.len()
            || keys
                .iter()
                .any(|k| model.protected(k) || current_asset(model, k).is_none())
        {
            model.protection.error = Some("保護する写真を確認できません。".into());
            return Command::done();
        }
        for key in &keys {
            changed.protected_entries.push(PersistentProtectedEntry {
                id: entry_id(operation, key),
                key: key.clone(),
            });
        }
        keys
    };
    if validate_membership(&changed).is_err() {
        model.protection.error = Some("保護する写真の記録が不正です。".into());
        return Command::done();
    }
    model.status = "保護の変更を保存しています。".into();
    model.error = None;
    if !model.protection.denied.extend(affected.iter().cloned()) {
        model.protection.error = Some(crate::journal_store::ERROR.into());
        return Command::done();
    }
    model.protection.image = None;
    model.busy = true;
    model.changed_during_work = false;
    let epoch = model.protection.generation.clone();
    let started = generation(model);
    Command::new(move |ctx| async move {
        // A revoked grant cannot begin durable unprotection. Once persistence is
        // submitted, its acknowledgement must still be processed after relock.
        if epoch.load(Ordering::Relaxed) != started {
            ctx.send_event(Event::ProtectedPersisted {
                state: changed,
                keys: affected,
                outcome: ProtectedPersistOutcome::NotApplied,
            });
            return;
        }
        let outcome = commit_membership(&catalog, revisions, &before, &changed);
        ctx.send_event(Event::ProtectedPersisted {
            state: changed,
            keys: affected,
            outcome,
        });
    })
}
fn ticket_matches(model: &Model, ticket: &StagedImageTicket) -> bool {
    match &ticket.authority {
        StagedImageAuthority::Protected(authority) => authority.current(model, ticket),
        _ => false,
    }
}
fn request_image(
    model: &mut Model,
    entry_id: &str,
    grant_id: &str,
    request_id: &str,
    kind: ProtectedImageKind,
) -> Command<crate::app::Effect, Event> {
    if !current_grant(model, grant_id, ProtectedPurpose::View)
        || crate::apple_visibility::valid_operation_id(request_id).is_err()
        || !model.protection.used_ids.insert(request_id.into())
    {
        return Command::done();
    }
    let Some(entry) = model.record::<PersistentProtectedEntry>(entry_id) else {
        return Command::done();
    };
    let Some(asset) = current_asset(model, &entry.key) else {
        return Command::done();
    };
    let remote_request = if asset.key.provider == Provider::Immich {
        model.session.as_ref().and_then(|s| {
            s.preview_request(&asset.key.asset_id, kind == ProtectedImageKind::Preview)
                .ok()
        })
    } else {
        None
    };
    let Some(grant) = model.protection.grant.as_ref() else {
        return Command::done();
    };
    let ticket = StagedImageTicket {
        request_id: request_id.into(),
        scene_id: grant.scene_id.clone(),
        generation: generation(model),
        key: entry.key.clone(),
        expected_revision: asset.revision.clone(),
        authority: StagedImageAuthority::Protected(ProtectedImageAuthority {
            entry_id: entry_id.into(),
            grant_id: grant_id.into(),
            kind,
            remote_request,
        }),
    };
    let session = model.session.clone();
    let epoch = model.protection.generation.clone();
    model.protection.image = None;
    model.protection.pending_image = Some(ticket.clone());
    staged_image::request(ticket, |ctx, ticket| async move {
        staged_image::read(
            &ctx,
            &ticket,
            async {
                let before = if ticket.key.provider == Provider::Immich {
                    Some(
                        session
                            .as_ref()
                            .ok_or("保存先を確認してください。")?
                            .asset(&ctx, &ticket.key.asset_id)
                            .await?,
                    )
                } else {
                    None
                };
                if epoch.load(Ordering::Relaxed) != ticket.generation {
                    return Err("閲覧を終了しました。".into());
                }
                if let Some(asset) = &before
                    && asset.record(&ticket.key.scope, None, None).revision
                        != ticket.expected_revision
                {
                    return Err("写真が変更されました。".into());
                }
                Ok(before)
            },
            async |before, _| {
                if let Some(before) = before {
                    let after = match session.as_ref() {
                        Some(session) => session.asset(&ctx, &ticket.key.asset_id).await.ok(),
                        None => None,
                    };
                    if !after.is_some_and(|after| {
                        before.updated_at == after.updated_at && before.checksum == after.checksum
                    }) {
                        return Err("写真の現在の状態を確認できません。".into());
                    }
                }
                Ok(())
            },
        )
        .await
    })
}

impl Store for ProtectedImageAuthority {
    fn current(&self, model: &Model, ticket: &StagedImageTicket) -> bool {
        model
            .protection
            .pending_image
            .as_ref()
            .is_some_and(|t| t.request_id == ticket.request_id)
            && current_grant(model, &self.grant_id, ProtectedPurpose::View)
            && ticket.generation == generation(model)
            && model
                .record::<PersistentProtectedEntry>(&self.entry_id)
                .is_some_and(|e| e.key == ticket.key)
            && current_asset(model, &ticket.key)
                .is_some_and(|a| a.revision == ticket.expected_revision)
    }

    fn valid_result(&self, ticket: &StagedImageTicket, result: &StagedImageResult) -> bool {
        result.matches_read(ticket)
            && result.full_access == Some(true)
            && (ticket.key.provider != Provider::Apple
                || result.fresh_apple_asset.as_ref().is_some_and(|a| {
                    a.key == ticket.key
                        && a.revision == ticket.expected_revision
                        && a.apple_visibility == AppleVisibility::Visible
                }))
    }

    fn publish(
        &self,
        _: &Model,
        ticket: StagedImageTicket,
        staged_id: String,
    ) -> Option<Command<Effect, Event>> {
        Some(staged_image::publish(ticket, staged_id, |_, _, _| {
            std::future::ready(true)
        }))
    }

    fn install(&self, model: &mut Model, ticket: StagedImageTicket, staged_id: String) {
        model.protection.image = Some(ProtectedImageAccess {
            request_id: ticket.request_id,
            entry_id: self.entry_id.clone(),
            grant_id: self.grant_id.clone(),
            staged_id,
            scene_id: ticket.scene_id,
            generation: ticket.generation,
            kind: self.kind,
        });
    }

    fn read_failed(&self, model: &mut Model, _: &StagedImageTicket) -> Command<Effect, Event> {
        model.protection.error = Some("保護した写真を取得できません。".into());
        Command::done()
    }

    fn publish_failed(
        &self,
        _: &mut Model,
        _: &StagedImageTicket,
        release: Command<Effect, Event>,
    ) -> Command<Effect, Event> {
        release
    }
}

pub(crate) fn reconcile(model: &mut Model) -> Command<crate::app::Effect, Event> {
    if model
        .protection
        .grant
        .pending_challenge()
        .or_else(|| model.protection.grant.as_ref())
        .is_some_and(|challenge| challenge.scope != scope(model))
    {
        return lock(model);
    }
    if model
        .protection
        .pending_image
        .as_ref()
        .is_some_and(|ticket| !ticket_matches(model, ticket))
    {
        model.protection.pending_image = None;
        if let Some(image) = model.protection.image.take() {
            return staged_image::release(StagedImageAuthorityKind::Protected, image.staged_id);
        }
    }
    Command::done()
}

fn scene_changed(
    model: &mut Model,
    scene_id: String,
    phase: ProtectionScenePhase,
) -> Command<crate::app::Effect, Event> {
    if model
        .protection
        .scene_id
        .as_ref()
        .is_some_and(|id| id != &scene_id)
    {
        let command = lock(model);
        model.protection.scene_id = Some(scene_id);
        model.protection.phase = phase;
        command
    } else {
        model.protection.scene_id = Some(scene_id);
        model.protection.phase = phase;
        match phase {
            ProtectionScenePhase::Background => lock(model),
            ProtectionScenePhase::Inactive => {
                if matches!(model.protection.grant, Elevation::Granted(_)) {
                    lock(model)
                } else {
                    model.protection.image = None;
                    release_all(None)
                }
            }
            ProtectionScenePhase::Active => {
                if matches!(
                    model.protection.grant,
                    Elevation::AuthenticatedWhileInactive(_)
                ) {
                    accept_auth(model)
                } else {
                    Command::done()
                }
            }
        }
    }
}

fn begin_auth(
    model: &mut Model,
    challenge_id: String,
    scene_id: String,
    purpose: ProtectedPurpose,
) -> Command<crate::app::Effect, Event> {
    if model.busy
        || !model.ready
        || model.protection.phase != ProtectionScenePhase::Active
        || model.protection.scene_id.as_ref() != Some(&scene_id)
        || crate::apple_visibility::valid_operation_id(&challenge_id).is_err()
        || !model.protection.used_ids.insert(challenge_id.clone())
    {
        model.protection.error = Some("認証を開始できません。".into());
        Command::done()
    } else {
        let release = lock(model);
        model.protection.error = None;
        let challenge = ProtectedChallenge {
            challenge_id,
            scene_id,
            purpose,
            scope: scope(model),
            generation: generation(model),
        };
        model.protection.grant = Elevation::Authenticating(challenge.clone());
        release.and(Command::new(move |ctx| async move {
            let result: Result<ProtectedAuthResult, _> = io(
                &ctx,
                ShellOperation::AuthenticateProtected {
                    challenge: challenge.clone(),
                },
            )
            .await;
            ctx.send_event(Event::ProtectedAuthCompleted {
                challenge,
                result: result.ok(),
            });
        }))
    }
}

fn auth_completed(
    model: &mut Model,
    challenge: &ProtectedChallenge,
    result: Option<&ProtectedAuthResult>,
) -> Command<crate::app::Effect, Event> {
    let Some(attempt) = model.protection.grant.pending_challenge().filter(|a| {
        a.challenge_id == challenge.challenge_id
            && a.generation == challenge.generation
            && a.scope == scope(model)
            && a.scene_id == challenge.scene_id
            && generation(model) == challenge.generation
    }) else {
        return Command::done();
    };
    if result.as_ref().is_some_and(|r| {
        r.challenge_id == challenge.challenge_id
            && r.scene_id == challenge.scene_id
            && r.scope == challenge.scope
            && r.outcome == ProtectedAuthOutcome::Success
    }) {
        if model.protection.phase == ProtectionScenePhase::Active {
            accept_auth(model)
        } else if model.protection.phase == ProtectionScenePhase::Inactive {
            model.protection.grant = Elevation::AuthenticatedWhileInactive(attempt.clone());
            Command::done()
        } else {
            lock(model)
        }
    } else {
        model.protection.grant = Elevation::Idle;
        model.protection.error = Some("認証を完了できませんでした。".into());
        Command::done()
    }
}

fn reconcile_durable(model: &mut Model, grant_id: &str) -> Command<crate::app::Effect, Event> {
    if model.busy
        || !model
            .write_gate()
            .is_uncertain(PersistenceUncertainty::ProtectionMembership)
        || model.write_gate().blocks(Gate::ProtectionRecovery)
        || !(current_grant(model, grant_id, ProtectedPurpose::View)
            || current_grant(model, grant_id, ProtectedPurpose::Protect))
    {
        return Command::done();
    }
    model.busy = true;
    let catalog = model.catalog.clone();
    Command::new(move |ctx| async move {
        let state = catalog
            .read(crate::journal_store::live_revision)
            .ok()
            .map(|_| SavedLibrary::default());
        ctx.send_event(Event::ProtectedReconciled { state });
    })
}

fn persisted(
    model: &mut Model,
    mut state: SavedLibrary,
    keys: Vec<AssetKey>,
    outcome: ProtectedPersistOutcome,
) -> Command<crate::app::Effect, Event> {
    model.busy = false;
    if model.changed_during_work {
        for snapshot in state
            .snapshots
            .iter_mut()
            .filter(|s| s.provider == Provider::Apple)
        {
            snapshot.access = ScanAccess::Unavailable;
        }
    }
    if outcome == ProtectedPersistOutcome::Applied {
        model
            .state
            .protected_entries
            .retain(|e| !keys.contains(&e.key));
        model
            .state
            .protected_entries
            .extend(state.protected_entries);
        for key in keys {
            model.protection.denied.remove(&key);
        }
        model.set_persistence_uncertain(PersistenceUncertainty::ProtectionMembership, false);
        model.protection.error = None;
    } else if outcome == ProtectedPersistOutcome::NotApplied {
        for key in keys {
            model.protection.denied.remove(&key);
        }
        model.set_persistence_uncertain(PersistenceUncertainty::ProtectionMembership, false);
        model.protection.error = Some("保護の変更は保存されませんでした。".into());
    } else {
        model.set_persistence_uncertain(PersistenceUncertainty::ProtectionMembership, true);
        model.protection.error = Some(
            "保護の変更を保存できません。写真は公開せず、現在の記録を確認してください。".into(),
        );
    }
    model.protection.image = None;
    Command::done()
}

#[cfg(test)]
mod snapshot_borrow_tests {
    use super::*;

    #[test]
    fn ordinary_state_borrows_until_a_new_denial_requires_an_overlay() {
        let mut model = Model::default();
        assert!(matches!(
            ordinary_state_view(&model),
            std::borrow::Cow::Borrowed(_)
        ));
        let key = AssetKey {
            provider: Provider::Immich,
            scope: "test-scope".into(),
            asset_id: "test-asset".into(),
        };
        model.protection.denied.insert(key.clone());
        model.immich_visibility.denied.insert(key.clone());
        let overlay = ordinary_state_view(&model);
        assert!(matches!(overlay, std::borrow::Cow::Owned(_)));
        assert_eq!(overlay.protected_entries.len(), 1);
        assert_eq!(overlay.protected_entries[0].key, key);
        assert!(model.state.protected_entries.is_empty());
        model
            .state
            .protected_entries
            .push(PersistentProtectedEntry {
                id: "persisted".into(),
                key,
            });
        let persisted = ordinary_state_view(&model);
        assert!(matches!(persisted, std::borrow::Cow::Borrowed(_)));
        assert_eq!(persisted.protected_entries[0].id, "persisted");
    }
}

#[cfg(test)]
mod connection_revocation_tests {
    use super::*;

    #[test]
    fn changing_a_connection_reference_closes_existing_protected_grants() -> Result<(), String> {
        // Owner scopes stay fixed: changing a credential reference alone must
        // revoke an already granted view, including for secondary accounts.
        for (field, value) in [
            (
                "connection",
                serde_json::json!({"address":"https://immich.test", "allowHTTP":false, "credentialID":"new-key"}),
            ),
            (
                "immichConnections",
                serde_json::json!([{"scope":"remote", "settings":{"address":"https://immich.test", "allowHTTP":false, "credentialID":"new-key"}, "version":{"major":2,"minor":0,"patch":0}}]),
            ),
            (
                "amazonConnection",
                serde_json::json!({"credentialID":"new-cookie", "ownerId":"owner", "scope":"amazon.co.jp|owner", "rootId":"root"}),
            ),
            (
                "amazonConnections",
                serde_json::json!([{"credentialID":"new-cookie", "ownerId":"owner", "scope":"amazon.co.jp|owner", "rootId":"root"}]),
            ),
        ] {
            let mut model = Model::default();
            let mut initial = serde_json::to_value(&model.state).map_err(|e| e.to_string())?;
            initial[field] = serde_json::from_str(&value.to_string().replace("new-", "old-"))
                .map_err(|e| e.to_string())?;
            model.state = serde_json::from_value(initial).map_err(|e| e.to_string())?;
            crate::session::seed(&model.catalog, &model.access, &model.state);
            model.protection.phase = ProtectionScenePhase::Active;
            model.protection.scene_id = Some("scene".into());
            model.protection.grant = Elevation::Granted(ProtectedChallenge {
                challenge_id: "grant".into(),
                scene_id: "scene".into(),
                purpose: ProtectedPurpose::View,
                scope: scope(&model),
                generation: generation(&model),
            });
            assert_eq!(view(&model).state, ProtectedViewState::Open);
            let mut saved = serde_json::to_value(&model.state).map_err(|e| e.to_string())?;
            saved[field] = value;
            model.state = serde_json::from_value(saved).map_err(|e| e.to_string())?;
            crate::session::seed(&model.catalog, &model.access, &model.state);
            assert_eq!(view(&model).state, ProtectedViewState::Locked, "{field}");
            let _ = reconcile(&mut model);
            assert!(matches!(model.protection.grant, Elevation::Idle), "{field}");
            assert_eq!(generation(&model), 1);
        }
        Ok(())
    }

    #[test]
    fn a_server_version_observation_does_not_revoke_a_granted_view() -> Result<(), String> {
        let state = serde_json::from_value(serde_json::json!({
            "schemaVersion": 12, "appleScope": "apple",
            "connection": null,
            "immichConnections": [{"scope":"remote", "settings":{"address":"https://immich.test", "allowHTTP":false, "credentialID":"key"}, "version":{"major":2,"minor":0,"patch":0}}]
        }))
        .map_err(|e| e.to_string())?;
        let mut model = Model {
            state,
            ..Model::default()
        };
        crate::session::seed(&model.catalog, &model.access, &model.state);
        model.protection.phase = ProtectionScenePhase::Active;
        model.protection.scene_id = Some("scene".into());
        model.protection.grant = Elevation::Granted(ProtectedChallenge {
            challenge_id: "grant".into(),
            scene_id: "scene".into(),
            purpose: ProtectedPurpose::View,
            scope: scope(&model),
            generation: generation(&model),
        });
        model.state.immich_connections[0].version.minor = 3;
        crate::session::seed(&model.catalog, &model.access, &model.state);
        assert_eq!(view(&model).state, ProtectedViewState::Open);
        let _ = reconcile(&mut model);
        assert_eq!(view(&model).state, ProtectedViewState::Open);
        Ok(())
    }
}
fn commit_membership(
    catalog: &suwop_catalog::Catalog,
    mut revisions: crate::journal_store::Revisions,
    before: &crate::app::SavedLibrary,
    changed: &crate::app::SavedLibrary,
) -> ProtectedPersistOutcome {
    use suwop_catalog::stage::JournalChange;
    let mut batch = Vec::new();
    for row in &before.protected_entries {
        if !changed.protected_entries.iter().any(|x| x.id == row.id) {
            let Some(rev) = revisions.get(row) else {
                return ProtectedPersistOutcome::NotApplied;
            };
            batch.push(JournalChange::Remove(row, rev));
        }
    }
    for row in &changed.protected_entries {
        if !before.protected_entries.iter().any(|x| x.id == row.id) {
            batch.push(JournalChange::Stage(row, None));
        }
    }
    match revisions.batch(catalog, &batch) {
        Ok(()) => ProtectedPersistOutcome::Applied,
        Err(suwop_catalog::CommitError::Unknown(_)) => ProtectedPersistOutcome::Unknown,
        Err(_) => ProtectedPersistOutcome::NotApplied,
    }
}
