//! Dedicated ephemeral password session. Never installed in the ordinary API-key session.
pub mod live;
pub mod media;
mod resource_policy;
pub mod video;
mod write_contract;
use crate::{
    app::{Context, Effect, Event, Gate, Model, ShellOperation, io},
    domain::{AssetKey, StoredAsset},
    immich::{Asset, HttpRequest, HttpResponse, Session},
    protection::ProtectionScenePhase,
    staged_image::{
        self, ImmichLockedImageAuthority, StagedImageAuthority, StagedImageAuthorityKind,
        StagedImageReleaseScope, StagedImageTicket, Store,
    },
};
use crux_core::Command;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
pub struct Secret(pub String);
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ImmichLockedState {
    #[default]
    Locked,
    Connecting,
    Open,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImmichLockedEntry {
    #[serde(default)]
    pub can_play_video: bool,
    /// Cached observation for presentation only; fresh pair proof remains mandatory.
    #[serde(default)]
    pub live_discovery: live::ImmichLockedLiveDiscovery,
    pub visibility_action: crate::immich_visibility::ImmichVisibilityActionHint,
    pub id: String,
    pub asset: StoredAsset,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImmichLockedImageAccess {
    #[serde(rename = "requestID")]
    pub request_id: String,
    #[serde(rename = "entryID")]
    pub entry_id: String,
    #[serde(rename = "grantID")]
    pub grant_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub generation: u64,
    #[serde(rename = "stagedID")]
    pub staged_id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImmichLockedView {
    pub server_address: Option<String>,
    pub state: ImmichLockedState,
    pub generation: u64,
    #[serde(rename = "leaseID")]
    pub lease_id: u64,
    #[serde(rename = "sceneID", skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<String>,
    #[serde(rename = "grantID", skip_serializing_if = "Option::is_none")]
    pub grant_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "swift-schema", schemars(skip))]
    #[cfg(any(test, feature = "test-support"))]
    pub entries: Option<Vec<ImmichLockedEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ImmichLockedImageAccess>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_lock_confirmed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_pending: Option<video::ImmichLockedVideoPending>,
    pub video_acquisition: Option<video::ImmichLockedVideoAcquisitionState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<video::ImmichLockedVideoAccess>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_pending: Option<live::ImmichLockedLivePending>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_acquisition: Option<live::ImmichLockedLiveAcquisitionState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<live::ImmichLockedLivePublication>,
}
#[derive(Clone)]
pub struct DedicatedSession {
    write_contract: Option<write_contract::LockedVisibilityWriteContract>,
    ordinary: Session,
    token: Secret,
}
impl std::fmt::Debug for DedicatedSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DedicatedSession([redacted])")
    }
}
impl DedicatedSession {
    fn request(&self, path: &str, method: &str, body: Option<Value>) -> HttpRequest {
        let mut request = self.ordinary.request(path, method, body);
        request.headers.remove("x-api-key");
        request.ordinary_content_authorization = None;
        request
            .headers
            .insert("Authorization".into(), format!("Bearer {}", self.token.0));
        request
    }
}
#[derive(Debug, Clone, Default)]
pub struct LockedEntries(std::sync::Arc<suwop_repository::session::Rows>);
impl LockedEntries {
    fn get(&self, id: &str) -> Option<ImmichLockedEntry> {
        self.0.get(id).ok().flatten()
    }
    fn iter(&self) -> impl Iterator<Item = ImmichLockedEntry> {
        let mut after = 0;
        std::iter::from_fn(move || {
            let page = self.0.page::<ImmichLockedEntry>(after).ok()?;
            after = page.last()?.0;
            Some(page.into_iter().map(|(_, v)| v))
        })
        .flatten()
    }
    fn clear(&mut self) {
        *self = Self::default();
    }
    fn push(&mut self, e: &ImmichLockedEntry) {
        if self.0.put(&e.id, e).is_err() {
            self.clear();
        }
    }
    fn remove(&mut self, id: &str) {
        if self.0.remove(id).is_err() {
            self.clear();
        }
    }
    #[cfg(test)]
    fn len(&self) -> usize {
        self.0.len()
    }
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
#[derive(Debug, Clone)]
pub struct OpenedSession {
    pub session: DedicatedSession,
    pub entries: LockedEntries,
    pub lease_deadline: std::time::Instant,
    pub hard_deadline: std::time::Instant,
}
#[derive(Default)]
pub struct ImmichLockedModel {
    video: video::VideoModel,
    live: live::LiveModel,
    refresh_id: u64,
    pub generation: Arc<AtomicU64>,
    phase: ProtectionScenePhase,
    active_scene: Option<String>,
    state: LockedSessionState,
    lease_id: u64,
    error: Option<String>,
    used_ids: suwop_repository::session::Rows,
}

enum LockedSessionState {
    Locked { cleanup_confirmation: Option<bool> },
    Connecting { scene_id: String, grant_id: String },
    Open(Box<OpenLockedSession>),
}
impl Default for LockedSessionState {
    fn default() -> Self {
        Self::Locked {
            cleanup_confirmation: None,
        }
    }
}

struct OpenLockedSession {
    scene_id: String,
    grant_id: String,
    session: DedicatedSession,
    hard_deadline: std::time::Instant,
    lease_deadline: std::time::Instant,
    entries: LockedEntries,
    selected_reads: crate::session::SessionMap<SelectedReadProof>,
    pending: Option<StagedImageTicket>,
    image: Option<ImmichLockedImageAccess>,
    refresh_busy: bool,
}
impl OpenLockedSession {
    fn new(scene_id: String, grant_id: String, result: OpenedSession) -> Self {
        Self {
            scene_id,
            grant_id,
            session: result.session,
            hard_deadline: result.hard_deadline,
            lease_deadline: result.lease_deadline,
            entries: result.entries,
            selected_reads: crate::session::SessionMap::default(),
            pending: None,
            image: None,
            refresh_busy: false,
        }
    }
}
impl ImmichLockedModel {
    fn open(&self) -> Option<&OpenLockedSession> {
        if let LockedSessionState::Open(open) = &self.state {
            Some(open)
        } else {
            None
        }
    }

    fn open_mut(&mut self) -> Option<&mut OpenLockedSession> {
        if let LockedSessionState::Open(open) = &mut self.state {
            Some(open)
        } else {
            None
        }
    }
}
impl std::fmt::Debug for ImmichLockedModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ImmichLockedModel([redacted])")
    }
}
#[derive(Debug, Clone, Copy)]
pub enum LockedFailure {
    Authentication,
    PinNotSet,
    PasswordUnavailable,
}
#[derive(Debug, Clone)]
pub struct OpenFailure {
    failure: LockedFailure,
    cleanup_confirmed: Option<bool>,
}
impl From<LockedFailure> for OpenFailure {
    fn from(failure: LockedFailure) -> Self {
        Self {
            failure,
            cleanup_confirmed: None,
        }
    }
}
impl From<String> for OpenFailure {
    fn from(_: String) -> Self {
        LockedFailure::Authentication.into()
    }
}
impl From<&str> for OpenFailure {
    fn from(_: &str) -> Self {
        LockedFailure::Authentication.into()
    }
}
impl LockedFailure {
    fn message(self) -> &'static str {
        match self {
            Self::Authentication => ERROR,
            Self::PinNotSet => {
                "Immich に PIN が設定されていません。Immich で設定してから開いてください。"
            }
            Self::PasswordUnavailable => {
                "この接続ではパスワード認証を利用できません。OAuth によるログインは未対応です。"
            }
        }
    }
}
impl From<String> for LockedFailure {
    fn from(_: String) -> Self {
        Self::Authentication
    }
}
impl From<&str> for LockedFailure {
    fn from(_: &str) -> Self {
        Self::Authentication
    }
}
mod selected_reads;
pub(crate) use selected_reads::clear_selected_read_proofs;
use selected_reads::{SelectedReadProof, current_selected_read};
const ERROR: &str =
    "ロックされた写真を確認できません。接続・パスワード認証・PIN を確認してください。";
fn epoch(model: &ImmichLockedModel) -> u64 {
    model.generation.load(Ordering::SeqCst)
}
fn check(generation: &AtomicU64, expected: u64) -> Result<(), String> {
    if generation.load(Ordering::SeqCst) == expected {
        Ok(())
    } else {
        Err(ERROR.into())
    }
}
async fn http(ctx: &Context, request: HttpRequest) -> Result<HttpResponse, String> {
    let response: HttpResponse = io(ctx, ShellOperation::Http(request))
        .await
        .map_err(|_| ERROR)?;
    if (200..300).contains(&response.status) {
        Ok(response)
    } else {
        Err(ERROR.into())
    }
}
async fn guarded(
    ctx: &Context,
    generation: &AtomicU64,
    expected: u64,
    request: HttpRequest,
) -> Result<Value, String> {
    check(generation, expected)?;
    let response = http(ctx, request).await?;
    check(generation, expected)?;
    Ok(response.body)
}
async fn status(
    ctx: &Context,
    generation: &AtomicU64,
    expected: u64,
    session: &DedicatedSession,
) -> Result<std::time::Instant, String> {
    let value = guarded(
        ctx,
        generation,
        expected,
        session.request("auth/status", "GET", None),
    )
    .await?;
    if value["isElevated"] != true || value["pinCode"] != true {
        return Err(ERROR.into());
    }
    let now = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| ERROR)?
            .as_millis(),
    )
    .map_err(|_| ERROR)?;
    let mut lease = 30_000_i64;
    for field in ["pinExpiresAt", "expiresAt"] {
        if let Some(raw) = value[field].as_str() {
            let expiry = chrono::DateTime::parse_from_rfc3339(raw)
                .map_err(|_| ERROR)?
                .timestamp_millis();
            lease = lease.min(expiry.saturating_sub(now).saturating_sub(5_000));
        }
    }
    let milliseconds = u64::try_from(lease).ok().filter(|n| *n > 0).ok_or(ERROR)?;
    Ok(std::time::Instant::now() + std::time::Duration::from_millis(milliseconds))
}
async fn cleanup(ctx: &Context, session: &DedicatedSession) -> bool {
    let locked = http(ctx, session.request("auth/session/lock", "POST", None))
        .await
        .is_ok();
    let logout = http(ctx, session.request("auth/logout", "POST", None))
        .await
        .is_ok_and(|r| r.body["successful"] == true);
    locked || logout
}
pub(crate) fn live_metadata_denied(model: &Model, key: &AssetKey) -> bool {
    model.live_placement.held.contains(key)
        || model.write_gate().blocks(Gate::LockedLiveMetadata)
        || denied(model, key)
}
fn denied(model: &Model, key: &AssetKey) -> bool {
    model.visibility(key).iter().any(|o| {
        o.key == *key
            && o.kind == crate::immich_visibility::ImmichVisibilityOperationKind::LockedTransition
            && o.outcome == crate::apple_visibility::VisibilityOutcome::Unknown
            && o.observation.is_none()
            && !current_selected_read(model, key)
    }) || model.write_gate().blocks(Gate::LockedMembership)
        || model.protection.denied.contains(key)
        || model.immich_visibility.denied.contains(key)
        || model.protected(key)
}
fn bound(model: &Model, session: &DedicatedSession) -> bool {
    model.session.as_ref().is_some_and(|s| {
        s.endpoint == session.ordinary.endpoint
            && s.user_id == session.ordinary.user_id
            && s.scope == session.ordinary.scope
    }) && model
        .roster()
        .connection
        .as_ref()
        .is_some_and(|c| c.address == session.ordinary.endpoint)
        && !model.write_gate().blocks(Gate::LockedMembership)
}
pub(crate) fn write_checked(model: &Model) -> bool {
    current(model)
}
pub(crate) fn write_supported(model: &Model) -> bool {
    current_open(model)
        .and_then(|open| open.session.write_contract.as_ref())
        .is_some_and(write_contract::LockedVisibilityWriteContract::valid)
}
fn entry_for_view(model: &Model, entry: &ImmichLockedEntry) -> ImmichLockedEntry {
    let mut entry = entry.clone();
    entry.can_play_video = video::eligible(&entry.asset);
    if model.visibility(&entry.asset.key).iter().any(|operation| {
        operation.key == entry.asset.key
            && operation.kind
                == crate::immich_visibility::ImmichVisibilityOperationKind::OrdinaryArchive
            && operation.outcome == crate::apple_visibility::VisibilityOutcome::Unknown
            && operation.observation.is_none()
    }) {
        entry.visibility_action = crate::immich_visibility::locked_action(entry.asset.key.clone());
    }
    if model.visibility(&entry.asset.key).iter().any(|operation| {
        operation.key == entry.asset.key && operation.selected_observation.is_some()
    }) {
        entry.visibility_action.can_lock = false;
        entry.visibility_action.can_show_timeline = false;
        entry.visibility_action.can_show_archive = false;
        if entry.visibility_action.reason.is_none() {
            entry.visibility_action.reason =
                Some(crate::immich_visibility::ImmichVisibilityUnsupportedReason::Unknown);
        }
    }
    if !crate::immich_visibility::durable_state_available(model)
        || !model.session.as_ref().is_some_and(|session| {
            crate::immich_visibility::mutation_key_available(
                model,
                &entry.asset.key,
                &session.scope,
            )
        })
    {
        crate::immich_visibility::unavailable_write_hint(&mut entry.visibility_action);
    } else if !write_supported(model) {
        crate::immich_visibility::gate_write_hint(
            &mut entry.visibility_action,
            crate::immich_visibility::ImmichVisibilityWriteAvailability::Unsupported,
        );
    }
    entry
}

#[derive(Debug, Deserialize)]
pub struct LockedPageRequest {
    grant: String,
    scene: String,
    generation: u64,
    lease: u64,
    after: i64,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct LockedPage {
    pub entries: Vec<ImmichLockedEntry>,
    pub next: Option<i64>,
}

#[must_use]
pub fn page(model: &Model, request: &LockedPageRequest) -> Option<LockedPage> {
    let open = current_open(model)?;
    if request.after < 0
        || request.scene != open.scene_id
        || request.grant != open.grant_id
        || request.generation != epoch(&model.immich_locked)
        || request.lease != model.immich_locked.lease_id
    {
        return None;
    }
    let rows = open
        .entries
        .0
        .page::<ImmichLockedEntry>(request.after)
        .ok()?;
    let next = rows.last().map(|(cursor, _)| *cursor).filter(|cursor| {
        open.entries
            .0
            .page::<ImmichLockedEntry>(*cursor)
            .is_ok_and(|p| !p.is_empty())
    });
    let entries = rows
        .into_iter()
        .filter(|(_, e)| !denied(model, &e.asset.key))
        .map(|(_, e)| entry_for_view(model, &e))
        .collect();
    current_open(model)?;
    Some(LockedPage { entries, next })
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn inspection(model: &Model) -> ImmichLockedView {
    let mut view = view(model);
    if let (Some(scene), Some(grant)) = (&view.scene_id, &view.grant_id) {
        view.entries = page(
            model,
            &LockedPageRequest {
                scene: scene.clone(),
                grant: grant.clone(),
                generation: view.generation,
                lease: view.lease_id,
                after: 0,
            },
        )
        .map(|p| p.entries);
    }
    view
}

#[must_use]
pub fn view(model: &Model) -> ImmichLockedView {
    let locked = &model.immich_locked;
    let open = current_open(model);
    ImmichLockedView {
        server_address: model
            .roster()
            .connection
            .as_ref()
            .map(|settings| &settings.address)
            .filter(|address| !address.is_empty())
            .cloned(),
        state: if open.is_some() {
            ImmichLockedState::Open
        } else if matches!(locked.state, LockedSessionState::Connecting { .. }) {
            ImmichLockedState::Connecting
        } else {
            ImmichLockedState::Locked
        },
        generation: epoch(locked),
        lease_id: locked.lease_id,
        scene_id: open.map(|open| open.scene_id.clone()),
        grant_id: open.map(|open| open.grant_id.clone()),
        #[cfg(any(test, feature = "test-support"))]
        entries: None,
        image: open.and_then(|open| {
            open.image.clone().filter(|image| {
                open.entries
                    .get(&image.entry_id)
                    .is_some_and(|e| e.id == image.entry_id && !denied(model, &e.asset.key))
            })
        }),
        error: locked.error.clone(),
        remote_lock_confirmed: match locked.state {
            LockedSessionState::Locked {
                cleanup_confirmation,
            } => cleanup_confirmation,
            _ => None,
        },
        video_pending: video::projection(model).0,
        video_acquisition: video::acquisition_projection(model),
        video: video::projection(model).1,
        live_pending: live::projection(model).0,
        live_acquisition: live::acquisition_projection(model),
        live: live::projection(model).1,
    }
}
/// Local revocation is synchronous; cleanup never restores capabilities.
pub fn close(model: &mut Model) -> Command<crate::app::Effect, Event> {
    let had_video = model.immich_locked.video.has_work();
    let had_live = live::has_work(model);
    let video_cleanup = video::stop(model).and(live::stop(model));
    let locked = &mut model.immich_locked;
    if locked.open().is_some_and(|open| open.refresh_busy) {
        model.busy = false;
    }
    locked.refresh_id = locked.refresh_id.wrapping_add(1);
    if matches!(locked.state, LockedSessionState::Locked { .. }) {
        return video_cleanup;
    }
    locked.generation.fetch_add(1, Ordering::SeqCst);
    let revoked_generation = epoch(locked);
    let generation = revoked_generation;
    let session = match std::mem::take(&mut locked.state) {
        LockedSessionState::Open(open) => Some(open.session),
        _ => None,
    };
    video_cleanup.and(Command::new(move |ctx| async move {
        staged_image::release_all(
            &ctx,
            StagedImageReleaseScope::ImmichLocked {
                generation: revoked_generation.saturating_sub(1),
            },
        )
        .await;
        for (had_media, kind) in [
            (had_video, media::LockedMediaKind::Video),
            (had_live, media::LockedMediaKind::Live),
        ] {
            if had_media {
                let _: Result<Value, _> = io(
                    &ctx,
                    ShellOperation::ReleaseImmichLockedMediaGeneration {
                        kind,
                        retry_cleanup: false,
                        generation: revoked_generation.saturating_sub(1),
                    },
                )
                .await;
            }
        }
        if let Some(session) = session {
            let confirmed = cleanup(&ctx, &session).await;
            ctx.send_event(Event::ImmichLockedClosed {
                generation,
                confirmed,
            });
        }
    }))
}

async fn open_session(
    ctx: &Context,
    ordinary: Session,
    generation: Arc<AtomicU64>,
    expected: u64,
    email: Secret,
    password: Secret,
    pin: Secret,
) -> Result<OpenedSession, OpenFailure> {
    let mut features_request = ordinary.request("server/features", "GET", None);
    features_request.headers.remove("x-api-key");
    let features = guarded(ctx, &generation, expected, features_request).await?;
    if features["passwordLogin"] != true {
        return Err(LockedFailure::PasswordUnavailable.into());
    }
    let mut login = ordinary.request(
        "auth/login",
        "POST",
        Some(json!({"email":email.0,"password":password.0})),
    );
    login.headers.remove("x-api-key");
    check(&generation, expected)?;
    // Parse the token even after local cancellation, so a late login can be cleaned up.
    let response = http(ctx, login).await.map_err(|_| OpenFailure {
        failure: LockedFailure::Authentication,
        cleanup_confirmed: Some(false),
    })?;
    let token = response.body["accessToken"]
        .as_str()
        .filter(|s| !s.is_empty() && !s.contains(['\r', '\n']))
        .ok_or(OpenFailure {
            failure: LockedFailure::Authentication,
            cleanup_confirmed: Some(false),
        })?
        .to_owned();
    let mut session = DedicatedSession {
        write_contract: None,
        ordinary,
        token: Secret(token),
    };
    let hard_deadline = std::time::Instant::now() + std::time::Duration::from_mins(15);
    let result =
        open_authenticated(ctx, &session, &generation, expected, &response.body, pin).await;
    match result {
        Ok((entries, lease_deadline)) => {
            session.write_contract =
                write_contract::observe(ctx, &session, &generation, expected).await;
            Ok(OpenedSession {
                session,
                entries,
                lease_deadline,
                hard_deadline,
            })
        }
        Err(failure) => {
            let confirmed = cleanup(ctx, &session).await;
            Err(OpenFailure {
                failure,
                cleanup_confirmed: Some(confirmed),
            })
        }
    }
}
async fn hydrate_locked_stack(
    ctx: &Context,
    generation: &AtomicU64,
    expected: u64,
    session: &DedicatedSession,
    asset: &mut Asset,
) -> Result<(), String> {
    if asset.stack == crate::domain::ImmichStackState::Unknown {
        status(ctx, generation, expected, session).await?;
        if let Ok(value) = guarded(
            ctx,
            generation,
            expected,
            session.request(&format!("assets/{}", asset.id), "GET", None),
        )
        .await
            && let Ok(fresh) = serde_json::from_value::<Asset>(value)
        {
            asset.adopt_stack(&fresh);
        }
        status(ctx, generation, expected, session).await?;
    }
    Ok(())
}

async fn open_authenticated(
    ctx: &Context,
    session: &DedicatedSession,
    generation: &AtomicU64,
    expected: u64,
    login: &Value,
    pin: Secret,
) -> Result<(LockedEntries, std::time::Instant), LockedFailure> {
    check(generation, expected)?;
    if login["userId"].as_str() != Some(&session.ordinary.user_id) {
        return Err(ERROR.into());
    }
    let user = guarded(
        ctx,
        generation,
        expected,
        session.request("users/me", "GET", None),
    )
    .await?;
    if user["id"].as_str() != Some(&session.ordinary.user_id) {
        return Err(ERROR.into());
    }
    let auth = guarded(
        ctx,
        generation,
        expected,
        session.request("auth/status", "GET", None),
    )
    .await?;
    if auth["password"] != true {
        return Err(LockedFailure::PasswordUnavailable);
    }
    if auth["pinCode"] != true {
        return Err(LockedFailure::PinNotSet);
    }
    guarded(
        ctx,
        generation,
        expected,
        session.request(
            "auth/session/unlock",
            "POST",
            Some(json!({"pinCode":pin.0})),
        ),
    )
    .await?;
    locked_inventory(ctx, session, generation, expected)
        .await
        .map_err(Into::into)
}

async fn locked_inventory(
    ctx: &Context,
    session: &DedicatedSession,
    generation: &AtomicU64,
    expected: u64,
) -> Result<(LockedEntries, std::time::Instant), String> {
    status(ctx, generation, expected, session).await?;
    let entries = LockedEntries::default();
    let mut cursor: Option<String> = None;

    let cursors = suwop_repository::session::Rows::default();
    for _ in 0..10_000 {
        let mut body = json!({"size":100,"withExif":true,"filter":{"visibility":{"in":["locked"]},"trashedAt":{"eq":null}},"orderBy":{"field":"fileCreatedAt","direction":"desc"}});
        if let Some(c) = &cursor {
            body["cursor"] = json!(c);
        }
        let page = guarded(
            ctx,
            generation,
            expected,
            session.request("search/metadata", "POST", Some(body)),
        )
        .await?;
        let assets: Vec<Asset> =
            serde_json::from_value(page["assets"]["items"].clone()).map_err(|_| ERROR)?;
        let items = page["assets"]["items"].as_array().ok_or(ERROR)?;
        for (mut asset, raw) in assets.into_iter().zip(items) {
            crate::immich::valid_id(&asset.id).map_err(|_| ERROR)?;
            if asset.owner_id != session.ordinary.user_id
                || asset.is_trashed
                || asset.visibility.as_deref() != Some("locked")
            {
                return Err(ERROR.into());
            }
            if entries.0.contains(&asset.id) {
                return Err(ERROR.into());
            }
            hydrate_locked_stack(ctx, generation, expected, session, &mut asset).await?;
            let record = asset.record(&session.ordinary.scope, None, None);
            entries
                .0
                .put(
                    &asset.id,
                    &ImmichLockedEntry {
                        can_play_video: false,
                        live_discovery: live::discovery_hint(&record, raw.get("livePhotoVideoId")),
                        visibility_action: crate::immich_visibility::hint(&record, true),
                        id: asset.id.clone(),
                        asset: record,
                    },
                )
                .map_err(|_| ERROR)?;
        }
        let next = page["assets"].get("nextCursor").ok_or(ERROR)?;
        if next.is_null() {
            return Ok((entries, status(ctx, generation, expected, session).await?));
        }
        let next = next
            .as_str()
            .filter(|value| !value.is_empty())
            .ok_or(ERROR)?;
        if !cursors.insert(next.to_owned()) {
            return Err(ERROR.into());
        }
        cursor = Some(next.to_owned());
    }
    Err(ERROR.into())
}

fn current(model: &Model) -> bool {
    current_open(model).is_some()
}
fn current_open(model: &Model) -> Option<&OpenLockedSession> {
    let locked = &model.immich_locked;
    let open = locked.open()?;
    (locked.phase == ProtectionScenePhase::Active
        && locked.active_scene.as_ref() == Some(&open.scene_id)
        && bound(model, &open.session)
        && std::time::Instant::now() < open.hard_deadline
        && std::time::Instant::now() < open.lease_deadline)
        .then_some(open)
}
fn timers(
    model: &mut Model,
    lease_deadline: std::time::Instant,
) -> Command<crate::app::Effect, Event> {
    let locked = &mut model.immich_locked;
    let LockedSessionState::Open(open) = &mut locked.state else {
        return close(model);
    };
    let now = std::time::Instant::now();
    let remaining = |deadline: std::time::Instant, at| {
        u32::try_from(deadline.saturating_duration_since(at).as_millis()).unwrap_or(u32::MAX)
    };
    let milliseconds = remaining(lease_deadline.min(open.hard_deadline), now).min(30_000);
    if milliseconds == 0 {
        return close(model);
    }
    locked.lease_id = locked.lease_id.wrapping_add(1);
    let expiry = now + std::time::Duration::from_millis(u64::from(milliseconds));
    let check = now + std::time::Duration::from_millis(u64::from(milliseconds * 2 / 3));
    open.lease_deadline = expiry;
    let grant_id = open.grant_id.clone();
    let generation = epoch(locked);
    let lease_id = locked.lease_id;
    Command::new(move |ctx| async move {
        let _: Result<Value, _> = io(
            &ctx,
            ShellOperation::ScheduleImmichLockedExpiry {
                grant_id: grant_id.clone(),
                generation,
                lease_id,
                milliseconds: remaining(expiry, std::time::Instant::now()),
            },
        )
        .await;
        let _: Result<Value, _> = io(
            &ctx,
            ShellOperation::ScheduleImmichLockedCheck {
                grant_id,
                generation,
                lease_id,
                milliseconds: remaining(check, std::time::Instant::now()),
            },
        )
        .await;
    })
}
async fn fresh(
    ctx: &Context,
    generation: &AtomicU64,
    ticket: &StagedImageTicket,
    session: &DedicatedSession,
    selected_proof: Option<&SelectedReadProof>,
) -> Result<(), String> {
    let value = guarded(
        ctx,
        generation,
        ticket.generation,
        session.request(&format!("assets/{}", ticket.key.asset_id), "GET", None),
    )
    .await?;
    if let Some(proof) = selected_proof {
        proof.verify(&value, session)?;
    }
    let asset: Asset = serde_json::from_value(value).map_err(|_| ERROR)?;
    if asset.id != ticket.key.asset_id
        || asset.owner_id != session.ordinary.user_id
        || asset.is_trashed
        || asset.visibility.as_deref() != Some("locked")
        || asset.record(&session.ordinary.scope, None, None).revision != ticket.expected_revision
    {
        return Err(ERROR.into());
    }
    Ok(())
}
fn refresh_inventory(
    model: &mut Model,
    grant: &str,
    scene: &str,
) -> Command<crate::app::Effect, Event> {
    if model.busy || !current(model) {
        return Command::done();
    }
    let locked = &mut model.immich_locked;
    let LockedSessionState::Open(open) = &mut locked.state else {
        return Command::done();
    };
    if open.grant_id != grant || open.scene_id != scene {
        return Command::done();
    }
    let session = open.session.clone();
    model.busy = true;
    open.refresh_busy = true;
    locked.refresh_id = locked.refresh_id.wrapping_add(1);
    let refresh_id = locked.refresh_id;
    let generation = locked.generation.load(Ordering::SeqCst);
    let shared = locked.generation.clone();
    model
        .immich_durable
        .visibility
        .generation
        .fetch_add(1, Ordering::SeqCst);
    open.entries.clear();
    open.selected_reads.clear();
    open.image = None;
    open.pending = None;
    locked.error = None;
    Command::new(move |ctx| async move {
        let result = locked_inventory(&ctx, &session, &shared, generation).await;
        ctx.send_event(Event::ImmichLockedRefreshed {
            generation,
            refresh_id,
            result,
        });
    })
}
fn pending_refresh(model: &Model, refresh_id: u64) -> bool {
    model.immich_locked.refresh_id == refresh_id
        && model
            .immich_locked
            .open()
            .is_some_and(|open| open.refresh_busy)
}
/// The completion must still belong to the active refresh and protected session.
/// Capture cancellation uses the same authority as accepting the refreshed inventory.
pub(crate) fn refresh_completion_is_current(
    model: &Model,
    generation: u64,
    refresh_id: u64,
) -> bool {
    pending_refresh(model, refresh_id)
        && epoch(&model.immich_locked) == generation
        && current(model)
}
fn refreshed_inventory(
    model: &mut Model,
    generation: u64,
    refresh_id: u64,
    result: Result<(LockedEntries, std::time::Instant), String>,
) -> Command<crate::app::Effect, Event> {
    if !pending_refresh(model, refresh_id) {
        return Command::done();
    }
    let accepted = refresh_completion_is_current(model, generation, refresh_id);
    let Some(open) = model.immich_locked.open_mut() else {
        return Command::done();
    };
    // A matching obsolete completion still releases its own pending refresh flags.
    open.refresh_busy = false;
    model.busy = false;
    if !accepted {
        return Command::done();
    }
    if let Ok((entries, deadline)) = result {
        open.entries = entries;
        model.immich_locked.error = None;
        timers(model, deadline)
    } else {
        model.immich_locked.error =
            Some("一覧を更新できませんでした。もう一度お試しください。".into());
        Command::done()
    }
}
pub fn update(event: Event, model: &mut Model) -> Option<Command<crate::app::Effect, Event>> {
    if let Some(command) = live::update(&event, model) {
        return Some(command);
    }
    if let Some(command) = video::update(event.clone(), model) {
        return Some(command);
    }
    Some(match event {
        Event::RefreshImmichLocked { grant_id, scene_id } => {
            refresh_inventory(model, &grant_id, &scene_id)
        }
        Event::ImmichLockedRefreshed {
            generation,
            refresh_id,
            result,
        } => refreshed_inventory(model, generation, refresh_id, result),
        Event::OpenImmichLocked {
            scene_id,
            request_id,
            email,
            password,
            pin_code,
        } => begin(model, scene_id, request_id, email, password, pin_code),
        Event::CloseImmichLocked => close(model),
        Event::SceneChanged {
            subsystem: crate::app::SceneSubsystem::ImmichLocked,
            scene_id,
            phase,
        } => scene_changed(model, scene_id, phase),
        Event::ImmichLockedOpened { generation, result } => opened(model, generation, result),
        Event::ImmichLockedClosed {
            generation,
            confirmed,
        } => {
            if epoch(&model.immich_locked) == generation
                && let LockedSessionState::Locked {
                    cleanup_confirmation,
                } = &mut model.immich_locked.state
            {
                *cleanup_confirmation = Some(confirmed);
            }
            Command::done()
        }
        Event::ExpireImmichLocked {
            grant_id,
            generation,
            lease_id,
        } => {
            if matching_lease(model, &grant_id, generation, lease_id) {
                close(model)
            } else {
                Command::done()
            }
        }
        Event::CheckImmichLockedSession {
            grant_id,
            generation,
            lease_id,
        } => check_session(model, grant_id, generation, lease_id),
        Event::ImmichLockedChecked {
            grant_id,
            generation,
            lease_id,
            result,
            video,
            live,
        } => checked(model, &grant_id, generation, lease_id, result, video, live),
        Event::RequestImmichLockedImage {
            entry_id,
            grant_id,
            request_id,
        } => {
            let cleanup = video::stop(model).and(live::stop(model));
            cleanup.and(request_image(model, entry_id, grant_id, request_id))
        }
        _ => return None,
    })
}
fn scene_changed(
    model: &mut Model,
    scene_id: String,
    phase: ProtectionScenePhase,
) -> Command<crate::app::Effect, Event> {
    if crate::immich::valid_id(&scene_id).is_err() {
        return Command::done();
    }
    if phase == ProtectionScenePhase::Active {
        let cleanup = if model
            .immich_locked
            .active_scene
            .as_ref()
            .is_some_and(|owner| owner != &scene_id)
        {
            close(model)
        } else {
            Command::done()
        };
        model.immich_locked.active_scene = Some(scene_id);
        model.immich_locked.phase = phase;
        cleanup
    } else if model.immich_locked.active_scene.as_ref() == Some(&scene_id) {
        model.immich_locked.phase = phase;
        close(model)
    } else {
        Command::done()
    }
}
fn matching_lease(model: &Model, grant_id: &str, generation: u64, lease_id: u64) -> bool {
    let locked = &model.immich_locked;
    epoch(locked) == generation
        && match &locked.state {
            LockedSessionState::Locked { .. } => false,
            LockedSessionState::Connecting { grant_id: id, .. } => id == grant_id,
            LockedSessionState::Open(open) => open.grant_id == grant_id,
        }
        && locked.lease_id == lease_id
}
fn begin(
    model: &mut Model,
    scene_id: String,
    request_id: String,
    email: Secret,
    password: Secret,
    pin_code: Secret,
) -> Command<crate::app::Effect, Event> {
    let released = close(model);
    if model.immich_locked.phase != ProtectionScenePhase::Active
        || model.immich_locked.active_scene.as_ref() != Some(&scene_id)
        || model.busy
        || model.write_gate().blocks(Gate::LockedMembership)
        || crate::immich::valid_id(&scene_id).is_err()
        || crate::immich::valid_id(&request_id).is_err()
        || !model.immich_locked.used_ids.insert(request_id.clone())
        || email.0.trim().is_empty()
        || password.0.is_empty()
        || pin_code.0.len() != 6
        || !pin_code.0.bytes().all(|b| b.is_ascii_digit())
    {
        model.immich_locked.error = Some(ERROR.into());
        return released;
    }
    let Some(ordinary) = model
        .session
        .clone()
        .filter(|s| s.version.major == 3 && s.version.minor >= 2)
    else {
        model.immich_locked.error = Some(ERROR.into());
        return released;
    };
    model
        .immich_locked
        .generation
        .fetch_add(1, Ordering::SeqCst);
    model.immich_locked.state = LockedSessionState::Connecting {
        scene_id,
        grant_id: request_id,
    };
    model.immich_locked.error = None;
    let generation = epoch(&model.immich_locked);
    let shared = model.immich_locked.generation.clone();
    released.and(Command::new(move |ctx| async move {
        let result = open_session(
            &ctx, ordinary, shared, generation, email, password, pin_code,
        )
        .await;
        ctx.send_event(Event::ImmichLockedOpened { generation, result });
    }))
}
// A callback may update only the immediately revoked attempt, before any newer opening.
fn closed_attempt(model: &Model, attempt: u64) -> bool {
    matches!(model.immich_locked.state, LockedSessionState::Locked { .. })
        && epoch(&model.immich_locked) == attempt.wrapping_add(1)
}
fn opened(
    model: &mut Model,
    generation: u64,
    result: Result<OpenedSession, OpenFailure>,
) -> Command<crate::app::Effect, Event> {
    let result = match result {
        Ok(result) => result,
        Err(failure) => {
            if epoch(&model.immich_locked) == generation {
                model.immich_locked.error = Some(failure.failure.message().into());
                let command = close(model);
                model.immich_locked.state = LockedSessionState::Locked {
                    cleanup_confirmation: failure.cleanup_confirmed,
                };
                return command;
            }
            if closed_attempt(model, generation) {
                model.immich_locked.state = LockedSessionState::Locked {
                    cleanup_confirmation: failure.cleanup_confirmed,
                };
            }
            return Command::done();
        }
    };
    let locked = &model.immich_locked;
    if let LockedSessionState::Connecting { scene_id, grant_id } = &locked.state
        && epoch(locked) == generation
        && locked.phase == ProtectionScenePhase::Active
        && locked.active_scene.as_ref() == Some(scene_id)
        && bound(model, &result.session)
    {
        for entry in result.entries.iter() {
            if denied(model, &entry.asset.key) && result.entries.0.remove(&entry.id).is_err() {
                return close(model);
            }
        }
        let lease_deadline = result.lease_deadline;
        model.immich_locked.state = LockedSessionState::Open(Box::new(OpenLockedSession::new(
            scene_id.clone(),
            grant_id.clone(),
            result,
        )));
        return timers(model, lease_deadline);
    }
    let release = if epoch(locked) == generation {
        close(model)
    } else {
        Command::done()
    };
    release.and(Command::new(move |ctx| async move {
        let confirmed = cleanup(&ctx, &result.session).await;
        ctx.send_event(Event::ImmichLockedClosed {
            generation: generation.wrapping_add(1),
            confirmed,
        });
    }))
}
fn check_session(
    model: &mut Model,
    grant_id: String,
    generation: u64,
    lease_id: u64,
) -> Command<crate::app::Effect, Event> {
    if !matching_lease(model, &grant_id, generation, lease_id) {
        return Command::done();
    }
    let Some(open) = current_open(model) else {
        return close(model);
    };
    let session = open.session.clone();
    let shared = model.immich_locked.generation.clone();
    let video_binding = video::heartbeat(model);
    let live_binding = live::heartbeat(model);
    let pending = open.pending.clone();
    let selected_proof = pending
        .as_ref()
        .and_then(|ticket| open.selected_reads.get(&ticket.key));
    Command::new(move |ctx| async move {
        let result = async {
            if let Some(binding) = &video_binding {
                video::check_heartbeat(&ctx, binding).await?;
            }
            if let Some(ticket) = &pending {
                fresh(&ctx, &shared, ticket, &session, selected_proof.as_ref()).await?;
            }
            status(&ctx, &shared, generation, &session).await
        }
        .await
        .ok();
        let live = if let Some(binding) = live_binding {
            Some(live::check_heartbeat(&ctx, binding).await)
        } else {
            None
        };
        ctx.send_event(Event::ImmichLockedChecked {
            grant_id,
            generation,
            lease_id,
            result,
            video: video_binding,
            live: live.map(Box::new),
        });
    })
}
fn checked(
    model: &mut Model,
    grant_id: &str,
    generation: u64,
    lease_id: u64,
    result: Option<std::time::Instant>,
    video: Option<video::VideoHeartbeat>,
    live: Option<Box<live::HeartbeatCompletion>>,
) -> Command<crate::app::Effect, Event> {
    if !matching_lease(model, grant_id, generation, lease_id) {
        Command::done()
    } else if !current(model) {
        close(model)
    } else if let Some(lease) = result {
        let renewed = video::renew(model, video, lease);
        timers(model, lease)
            .and(renewed)
            .and(live::checked(model, live.map(|completion| *completion)))
    } else {
        model.immich_locked.error = Some(ERROR.into());
        close(model)
    }
}
fn request_image(
    model: &mut Model,
    entry_id: String,
    grant_id: String,
    request_id: String,
) -> Command<crate::app::Effect, Event> {
    let Some(open) = current_open(model) else {
        return close(model);
    };
    if open.grant_id != grant_id
        || crate::immich::valid_id(&request_id).is_err()
        || !model.immich_locked.used_ids.insert(request_id.clone())
    {
        return Command::done();
    }
    let Some(open) = model.immich_locked.open() else {
        return close(model);
    };
    let Some(entry) = open
        .entries
        .get(&entry_id)
        .filter(|e| !denied(model, &e.asset.key))
    else {
        return Command::done();
    };
    let session = open.session.clone();
    let Ok(mut request) = session
        .ordinary
        .preview_request(&entry.asset.key.asset_id, true)
    else {
        return Command::done();
    };
    request.headers.remove("x-api-key");
    request.ordinary_content_authorization = None;
    request.headers.insert(
        "Authorization".into(),
        format!("Bearer {}", session.token.0),
    );
    let ticket = StagedImageTicket {
        request_id,
        scene_id: open.scene_id.clone(),
        generation: epoch(&model.immich_locked),
        key: entry.asset.key,
        expected_revision: entry.asset.revision,
        authority: StagedImageAuthority::ImmichLocked(ImmichLockedImageAuthority {
            entry_id,
            grant_id,
            request,
        }),
    };
    let Some(open) = model.immich_locked.open_mut() else {
        return close(model);
    };
    let selected_proof = open.selected_reads.get(&ticket.key);
    let old = open.image.take();
    open.pending = Some(ticket.clone());
    let shared = model.immich_locked.generation.clone();
    let command = staged_image::request(ticket, |ctx, ticket| async move {
        staged_image::read(
            &ctx,
            &ticket,
            async {
                status(&ctx, &shared, ticket.generation, &session).await?;
                fresh(&ctx, &shared, &ticket, &session, selected_proof.as_ref()).await
            },
            async |(), result| {
                check(&shared, ticket.generation)?;
                if !result.matches_read(&ticket) {
                    return Err(ERROR.into());
                }
                fresh(&ctx, &shared, &ticket, &session, selected_proof.as_ref()).await?;
                status(&ctx, &shared, ticket.generation, &session).await?;
                Ok(())
            },
        )
        .await
    });
    if let Some(old) = old {
        staged_image::release(StagedImageAuthorityKind::ImmichLocked, old.staged_id).and(command)
    } else {
        command
    }
}

impl Store for ImmichLockedImageAuthority {
    fn current(&self, model: &Model, ticket: &StagedImageTicket) -> bool {
        let Some(open) = current_open(model) else {
            return false;
        };
        epoch(&model.immich_locked) == ticket.generation
            && open.grant_id == self.grant_id
            && open.scene_id == ticket.scene_id
            && open
                .pending
                .as_ref()
                .is_some_and(|p| p.request_id == ticket.request_id)
            && !denied(model, &ticket.key)
            && open.entries.iter().any(|e| {
                e.id == self.entry_id
                    && e.asset.key == ticket.key
                    && e.asset.revision == ticket.expected_revision
            })
    }

    fn publish(
        &self,
        model: &Model,
        ticket: StagedImageTicket,
        staged_id: String,
    ) -> Option<Command<Effect, Event>> {
        let open = model.immich_locked.open()?;
        let session = open.session.clone();
        let shared = model.immich_locked.generation.clone();
        let proof = open.selected_reads.get(&ticket.key);
        Some(staged_image::publish(
            ticket,
            staged_id,
            |ctx, ticket, matches| async move {
                matches
                    && fresh(&ctx, &shared, &ticket, &session, proof.as_ref())
                        .await
                        .is_ok()
                    && status(&ctx, &shared, ticket.generation, &session)
                        .await
                        .is_ok()
            },
        ))
    }

    fn install(&self, model: &mut Model, ticket: StagedImageTicket, staged_id: String) {
        let Some(open) = model.immich_locked.open_mut() else {
            return;
        };
        open.image = Some(ImmichLockedImageAccess {
            request_id: ticket.request_id,
            entry_id: self.entry_id.clone(),
            grant_id: self.grant_id.clone(),
            scene_id: ticket.scene_id,
            generation: ticket.generation,
            staged_id,
        });
    }

    fn read_failed(&self, model: &mut Model, _: &StagedImageTicket) -> Command<Effect, Event> {
        model.immich_locked.error = Some(ERROR.into());
        close(model)
    }

    fn publish_failed(
        &self,
        model: &mut Model,
        _: &StagedImageTicket,
        release: Command<Effect, Event>,
    ) -> Command<Effect, Event> {
        release.and(close(model))
    }
}

/// Every canonical mutation/provider update revokes the isolated surface before async work.
#[must_use]
pub fn invalidates(event: &Event) -> bool {
    event.policy().invalidates_locked_surface
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locked_login_shows_only_a_nonempty_configured_server_address() {
        let mut model = crate::app::TestLibrary::default();
        assert!(view(&model).server_address.is_none());
        let mut settings = crate::app::ConnectionSettings {
            address: String::new(),
            allow_http: false,
            credential_id: "stored".into(),
        };
        model.state.connection = Some(settings.clone());
        assert!(view(&model).server_address.is_none());
        settings.address = "https://fixture.invalid".into();
        model.state.connection = Some(settings);
        crate::session::seed(&model.catalog, &model.access, &model.state);
        let projection = view(&model);
        assert_eq!(
            projection.server_address.as_deref(),
            Some("https://fixture.invalid")
        );
        assert_eq!(projection.state, ImmichLockedState::Locked);
    }

    pub(super) fn open_model() -> crate::app::TestLibrary {
        let ordinary = Session {
            ordinary_content_guard: None,
            ordinary_content_context: None,
            endpoint: "https://fixture.example/api".into(),
            key: "key".into(),
            user_id: "owner".into(),
            scope: "scope".into(),
            version: crate::immich::Version {
                major: 3,
                minor: 2,
                patch: 4,
            },
        };
        let mut model = crate::app::TestLibrary::default();
        model.state.connection = Some(crate::app::ConnectionSettings {
            address: ordinary.endpoint.clone(),
            allow_http: false,
            credential_id: "credential".into(),
        });
        crate::session::seed(&model.catalog, &model.access, &model.state);
        model.session = Some(ordinary.clone());
        model.immich_locked.phase = ProtectionScenePhase::Active;
        model.immich_locked.active_scene = Some("scene".into());
        model.immich_locked.state = LockedSessionState::Open(Box::new(OpenLockedSession::new(
            "scene".into(),
            "grant".into(),
            OpenedSession {
                session: DedicatedSession {
                    write_contract: None,
                    ordinary,
                    token: Secret("secret".into()),
                },
                hard_deadline: std::time::Instant::now() + std::time::Duration::from_mins(15),
                lease_deadline: std::time::Instant::now(),
                entries: LockedEntries::default(),
            },
        )));
        model
    }
    fn pending_refresh_model() -> Result<crate::app::TestLibrary, String> {
        let mut model = open_model();
        let open = model.immich_locked.open_mut().ok_or("open session")?;
        open.lease_deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        open.refresh_busy = true;
        model.immich_locked.refresh_id = 7;
        model.busy = true;
        Ok(model)
    }
    #[test]
    fn refresh_completion_requires_pending_identity_generation_and_current_session()
    -> Result<(), String> {
        for invalid in 0..7 {
            let mut model = pending_refresh_model()?;
            match invalid {
                0 => model.immich_locked.refresh_id += 1,
                1 => {
                    model
                        .immich_locked
                        .open_mut()
                        .ok_or("open session")?
                        .refresh_busy = false;
                }
                2 => {
                    model.immich_locked.generation.store(1, Ordering::SeqCst);
                }
                3 => {
                    model
                        .immich_locked
                        .open_mut()
                        .ok_or("open session")?
                        .lease_deadline = std::time::Instant::now();
                }
                4 => model.immich_locked.active_scene = Some("another-scene".into()),
                5 => model.session = None,
                _ => {}
            }
            assert_eq!(refresh_completion_is_current(&model, 0, 7), invalid == 6);
            let mut command = refreshed_inventory(&mut model, 0, 7, Err("refresh failed".into()));
            assert_eq!(command.effects().count(), 0);
            // Preserve the reducer's pending-flag cleanup even when the matching
            // completion cannot publish inventory (expired/foreign generation/session).
            assert_eq!(model.busy, invalid < 2);
            assert!(!pending_refresh(&model, model.immich_locked.refresh_id) || invalid == 0);
            assert_eq!(model.immich_locked.error.is_some(), invalid == 6);
        }
        Ok(())
    }
    #[test]
    fn current_refresh_completion_still_cancels_an_exact_capture() -> Result<(), String> {
        use crux_core::App;
        let mut model = pending_refresh_model()?;
        model.ready = true;
        model.state.schema_version = crate::immich_live_writes::CURRENT_SCHEMA_VERSION;
        model.busy = false;
        let open = model.immich_locked.open_mut().ok_or("open session")?;
        open.refresh_busy = false;
        open.session.write_contract =
            write_contract::LockedVisibilityWriteContract::parse(&serde_json::json!({
                "major":3,"minor":3,"patch":3,"prerelease":null
            }));
        let mut capture = crate::app::Suwop.update(
            Event::PrepareImmichVisibility {
                key: crate::domain::AssetKey {
                    provider: crate::domain::Provider::Immich,
                    scope: "scope".into(),
                    asset_id: "33333333-3333-4333-8333-333333333333".into(),
                },
                to: crate::immich_visibility::ImmichVisibility::Locked,
                operation_id: "44444444-4444-4444-8444-444444444444".into(),
                grant_id: "grant".into(),
                scene_id: "scene".into(),
            },
            &mut model,
        );
        let effects: Vec<_> = capture.effects().collect();
        assert_eq!(effects.len(), 1);
        assert!(matches!(&effects[0], crate::app::Effect::Io(r)
            if matches!(r.operation, ShellOperation::CapturePrivateMediaKey { .. })));
        // Seed a pending current completion at the interception boundary. The public
        // busy guard normally serializes refresh and capture admission.
        model
            .immich_locked
            .open_mut()
            .ok_or("open session")?
            .refresh_busy = true;
        let mut cancelled = crate::app::Suwop.update(
            Event::ImmichLockedRefreshed {
                generation: 0,
                refresh_id: 7,
                result: Err("refresh failed".into()),
            },
            &mut model,
        );
        let cleanup: Vec<_> = cancelled.effects().collect();
        assert_eq!(cleanup.len(), 1);
        assert!(matches!(&cleanup[0], crate::app::Effect::Io(r)
        if matches!(r.operation, ShellOperation::DrainCapturedPrivateMedia {
            cancel_before_capture: true, retry_cleanup: false, ..
        })));
        assert!(!model.busy);
        assert!(!pending_refresh(&model, 7));
        assert!(model.immich_locked.error.is_some());
        Ok(())
    }
    #[test]
    fn expired_display_lease_cannot_be_renewed_by_delayed_refresh_response() {
        let mut model = open_model();
        let _ = update(
            Event::ImmichLockedChecked {
                grant_id: "grant".into(),
                generation: 0,
                lease_id: 0,
                result: Some(std::time::Instant::now() + std::time::Duration::from_secs(30)),
                video: None,
                live: None,
            },
            &mut model,
        );
        assert_eq!(view(&model).state, ImmichLockedState::Locked);
        assert!(model.immich_locked.open().is_none());
    }
    #[test]
    fn hard_deadline_and_delayed_open_evidence_never_start_new_display_lease() -> Result<(), String>
    {
        let mut model = open_model();
        model
            .immich_locked
            .open_mut()
            .ok_or("open session")?
            .hard_deadline = std::time::Instant::now();
        let _ = timers(
            &mut model,
            std::time::Instant::now() + std::time::Duration::from_secs(30),
        );
        assert!(model.immich_locked.open().is_none());
        let mut model = open_model();
        let _ = timers(&mut model, std::time::Instant::now());
        assert!(model.immich_locked.open().is_none());
        Ok(())
    }
    #[test]
    fn stale_successful_open_cleanup_reports_truth_without_overwriting_a_new_generation()
    -> Result<(), String> {
        for confirmed in [true, false] {
            for newer in 0..3 {
                let mut model = open_model();
                let result = OpenedSession {
                    session: model
                        .immich_locked
                        .open()
                        .ok_or("open session")?
                        .session
                        .clone(),
                    entries: LockedEntries::default(),
                    lease_deadline: std::time::Instant::now() + std::time::Duration::from_secs(30),
                    hard_deadline: std::time::Instant::now() + std::time::Duration::from_mins(15),
                };
                model.immich_locked.state = LockedSessionState::default();
                model.immich_locked.generation.store(2, Ordering::SeqCst);
                let mut command = opened(&mut model, 1, Ok(result.clone()));
                let mut attempts = 0;
                loop {
                    let effects: Vec<_> = command.effects().collect();
                    if effects.is_empty() {
                        break;
                    }
                    for crate::app::Effect::Io(mut request) in effects {
                        let ShellOperation::Http(http) = &request.operation else {
                            return Err("unexpected stale cleanup effect".into());
                        };
                        attempts += 1;
                        if http.url.ends_with("auth/logout") && newer > 0 {
                            model
                                .immich_locked
                                .generation
                                .store(if newer == 1 { 3 } else { 4 }, Ordering::SeqCst);
                            model.immich_locked.state = if newer == 1 {
                                LockedSessionState::Open(Box::new(OpenLockedSession::new(
                                    "scene".into(),
                                    "new-grant".into(),
                                    result.clone(),
                                )))
                            } else {
                                LockedSessionState::Locked {
                                    cleanup_confirmation: Some(!confirmed),
                                }
                            };
                        }
                        let response = if confirmed {
                            crate::app::ShellResponse {
                                value: Some(json!({"status":200,"body":{"successful":true}})),
                                error: None,
                            }
                        } else {
                            crate::app::ShellResponse {
                                value: None,
                                error: Some("unavailable".into()),
                            }
                        };
                        request.resolve(response).map_err(|_| "cleanup resolve")?;
                    }
                }
                for event in command.events() {
                    let _ = update(event, &mut model);
                }
                assert_eq!(attempts, 2);
                let projection = view(&model);
                assert_eq!(
                    projection.remote_lock_confirmed,
                    match newer {
                        0 => Some(confirmed),
                        1 => None,
                        _ => Some(!confirmed),
                    }
                );
                assert_eq!(
                    projection.state,
                    if newer == 1 {
                        ImmichLockedState::Open
                    } else {
                        ImmichLockedState::Locked
                    }
                );
                assert_eq!(
                    projection.grant_id.as_deref(),
                    (newer == 1).then_some("new-grant")
                );
                assert!(projection.image.is_none());
            }
        }
        Ok(())
    }
    #[test]
    fn delayed_roster_projection_rejects_new_operation_session_and_protection() -> Result<(), String>
    {
        for invalid in [
            "",
            "operation",
            "session",
            "protected",
            "scope",
            "witness",
            "journal",
        ] {
            let mut model = open_model();
            model
                .immich_locked
                .open_mut()
                .ok_or("open session")?
                .lease_deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            let facts = crate::immich_visibility::facts(
                &json!({"id":"33333333-3333-4333-8333-333333333333","ownerId":"owner","type":"IMAGE","originalFileName":"fresh-name.jpg","checksum":"a".repeat(40),"fileCreatedAt":"2026-01-01T00:00:00Z","fileModifiedAt":"2026-01-01T00:00:00Z","updatedAt":"fresh-revision","isFavorite":false,"isOffline":false,"isTrashed":false,"visibility":"locked","livePhotoVideoId":null,"stack":null}),
                "scope",
                "owner",
            )?;
            let capability = visibility_session(&model, "grant", "scene").ok_or("capability")?;
            model.state.immich_visibility_operations.push(
                crate::immich_visibility::ImmichVisibilityOperation {
                    kind: crate::immich_visibility::ImmichVisibilityOperationKind::LockedTransition,
                    id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".into(),
                    scope: "scope".into(),
                    key: facts.key.clone(),
                    witness_digest: facts.witness.clone(),
                    from: crate::immich_visibility::ImmichVisibility::Timeline,
                    to: crate::immich_visibility::ImmichVisibility::Locked,
                    outcome: crate::apple_visibility::VisibilityOutcome::Applied,
                    observation: Some(facts.visibility),
                    album_membership_observation:
                        crate::immich_visibility::AlbumMembershipObservation::NotChecked,
                    selected_observation: None,
                },
            );
            match invalid {
                "operation" => {
                    model
                        .immich_durable
                        .visibility
                        .generation
                        .fetch_add(1, Ordering::SeqCst);
                }
                "session" => {
                    model
                        .immich_locked
                        .generation
                        .fetch_add(1, Ordering::SeqCst);
                }
                "protected" => {
                    model.protection.denied.insert(facts.key.clone());
                }
                "scope" => {
                    model.session.as_mut().ok_or("session")?.scope = "other".into();
                }
                "witness" => {
                    model.state.immich_visibility_operations[0].witness_digest = "b".repeat(64);
                }
                "journal" => {
                    model.state.immich_visibility_operations.clear();
                }
                _ => {}
            }
            for r in &model.state.immich_visibility_operations {
                model
                    .catalog
                    .write(|tx| tx.fixture_journal(r))
                    .map_err(|e| e.to_string())?;
            }
            publish_visibility_entry(
                &mut model,
                crate::immich_visibility::VerifiedVisibilityProjection {
                    capability,
                    operation_id: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa".into(),
                    facts,
                },
            );
            let entries = &model.immich_locked.open().ok_or("open session")?.entries;
            assert_eq!(entries.len(), usize::from(invalid.is_empty()));
            if invalid.is_empty() {
                assert_eq!(
                    entries.iter().next().ok_or("entry")?.asset.name,
                    "fresh-name.jpg"
                );
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct VisibilitySession {
    projection_generation: Arc<AtomicU64>,
    expected_projection: u64,
    pub session: DedicatedSession,
    pub generation: Arc<AtomicU64>,
    pub expected: u64,
    pub grant_id: String,
    pub scene_id: String,
    hard_deadline: std::time::Instant,
    lease_deadline: std::time::Instant,
}
pub(crate) fn visibility_session(
    model: &Model,
    grant: &str,
    scene: &str,
) -> Option<VisibilitySession> {
    let open = current_open(model)?;
    if open.grant_id != grant || open.scene_id != scene {
        return None;
    }
    Some(VisibilitySession {
        projection_generation: model.immich_durable.visibility.generation.clone(),
        expected_projection: model
            .immich_durable
            .visibility
            .generation
            .load(Ordering::SeqCst),
        session: open.session.clone(),
        generation: model.immich_locked.generation.clone(),
        expected: epoch(&model.immich_locked),
        grant_id: grant.into(),
        scene_id: scene.into(),
        hard_deadline: open.hard_deadline,
        lease_deadline: open.lease_deadline,
    })
}
impl VisibilitySession {
    pub(crate) fn scope(&self) -> &str {
        &self.session.ordinary.scope
    }
    pub(crate) fn owner(&self) -> &str {
        &self.session.ordinary.user_id
    }
    pub(crate) fn valid(&self) -> Result<(), String> {
        check(&self.generation, self.expected)?;
        check(&self.projection_generation, self.expected_projection)?;
        let now = std::time::Instant::now();
        if now >= self.hard_deadline || now >= self.lease_deadline {
            return Err("認証の有効時間が終了しました。もう一度認証してください。".into());
        }
        Ok(())
    }
    pub(crate) async fn status(&self, ctx: &Context) -> Result<(), String> {
        self.valid()?;
        status(ctx, &self.generation, self.expected, &self.session).await?;
        self.valid()
    }
    fn visibility_remaining(&self) -> Result<std::time::Duration, String> {
        self.hard_deadline
            .min(self.lease_deadline)
            .checked_duration_since(std::time::Instant::now())
            .ok_or_else(|| ERROR.into())
    }
    fn visibility_remaining_milliseconds(&self) -> Result<u64, String> {
        u64::try_from(self.visibility_remaining()?.as_millis()).map_err(|_| ERROR.into())
    }
    fn visibility_deadline(&self) -> Result<u64, String> {
        let deadline = std::time::SystemTime::now()
            .checked_add(self.visibility_remaining()?)
            .ok_or(ERROR)?
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| ERROR)?
            .as_millis();
        u64::try_from(deadline).map_err(|_| ERROR.into())
    }
    pub(crate) async fn submit_live_visibility(
        &self,
        ctx: &Context,
        permit: &crate::immich_live_writes::runtime::executor::Submission,
    ) -> crate::immich_live_writes::runtime::executor::SubmissionResult {
        use crate::immich_live_writes::runtime::executor::SubmissionResult;
        let request = (|| {
            permit.verify(self)?;
            let proof = self.session.write_contract.as_ref().ok_or(ERROR)?;
            if !proof.valid() {
                return Err(ERROR.to_owned());
            }
            let mut request = self.session.request(
                "assets",
                "PUT",
                Some(json!({"ids":[permit.key().asset_id],"visibility":permit.destination()})),
            );
            request.immich_visibility_authorization =
                Some(crate::immich_visibility::ImmichVisibilityAuthorization {
                    remaining_milliseconds: self.visibility_remaining_milliseconds()?,
                    operation_id: permit.step_id().into(),
                    grant_id: self.grant_id.clone(),
                    scene_id: self.scene_id.clone(),
                    generation: self.expected,
                });
            permit.verify(self)?;
            Ok::<_, String>(request)
        })();
        let Ok(request) = request else {
            return SubmissionResult::NotSubmitted;
        };
        SubmissionResult::Response(
            crate::app::io(ctx, crate::app::ShellOperation::Http(request)).await,
        )
    }
    pub(crate) async fn mutate_visibility(
        &self,
        ctx: &Context,
        operation: &crate::immich_visibility::ImmichVisibilityOperation,
    ) -> Result<Value, String> {
        self.valid()?;
        if !self
            .session
            .write_contract
            .as_ref()
            .is_some_and(write_contract::LockedVisibilityWriteContract::valid)
        {
            return Err(ERROR.into());
        }
        if operation.scope != self.scope() {
            return Err(ERROR.into());
        }
        crate::immich::valid_id(&operation.key.asset_id)?;
        let mut request = self.session.request(
            "assets",
            "PUT",
            Some(json!({"ids":[operation.key.asset_id],"visibility":operation.to})),
        );
        request.immich_visibility_authorization =
            Some(crate::immich_visibility::ImmichVisibilityAuthorization {
                remaining_milliseconds: self.visibility_remaining_milliseconds()?,
                operation_id: operation.id.clone(),
                grant_id: self.grant_id.clone(),
                scene_id: self.scene_id.clone(),
                generation: self.expected,
            });
        let response = guarded(ctx, &self.generation, self.expected, request).await?;
        self.valid()?;
        Ok(response)
    }
    pub(crate) async fn json(
        &self,
        ctx: &Context,
        path: &str,
        method: &str,
        body: Option<Value>,
    ) -> Result<Value, String> {
        self.valid()?;
        let value = guarded(
            ctx,
            &self.generation,
            self.expected,
            self.session.request(path, method, body),
        )
        .await?;
        self.valid()?;
        Ok(value)
    }
}
pub(crate) fn clear_visibility_key_image(model: &mut Model, key: &AssetKey) {
    if let Some(open) = model.immich_locked.open_mut() {
        open.clear_key_image(key);
    }
}
impl OpenLockedSession {
    fn clear_key_image(&mut self, key: &AssetKey) {
        self.selected_reads.remove(key);
        // Access carries an entry ID, so resolve its full key before removing rows.
        let image_matches = self.image.as_ref().is_some_and(|image| {
            self.entries
                .iter()
                .any(|entry| entry.id == image.entry_id && entry.asset.key == *key)
        });
        if image_matches {
            self.image = None;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|ticket| ticket.key == *key)
        {
            self.pending = None;
        }
    }
}
pub(crate) fn remove_visibility_entry(model: &mut Model, key: &AssetKey) {
    if let Some(open) = model.immich_locked.open_mut() {
        open.remove_entry(key);
    }
}
impl OpenLockedSession {
    fn remove_entry(&mut self, key: &AssetKey) {
        self.clear_key_image(key);
        self.entries.remove(&key.asset_id);
    }
}
pub(crate) fn publish_visibility_entry(
    model: &mut Model,
    projection: crate::immich_visibility::VerifiedVisibilityProjection,
) {
    let facts = projection.facts;
    let key = &facts.key;
    if projection.capability.valid().is_err()
        || !current_open(model).is_some_and(|open| {
            open.grant_id == projection.capability.grant_id
                && open.scene_id == projection.capability.scene_id
        })
        || epoch(&model.immich_locked) != projection.capability.expected
        || key.scope != projection.capability.scope()
        || !bound(model, &projection.capability.session)
        || model.protection.denied.contains(key)
        || model.protected(key)
        || !model.visibility(key).iter().any(|o| {
            o.id == projection.operation_id
                && o.kind
                    == crate::immich_visibility::ImmichVisibilityOperationKind::LockedTransition
                && o.key == *key
                && o.witness_digest == facts.witness
                && o.observation == Some(facts.visibility)
        })
    {
        return;
    }
    let Some(open) = model.immich_locked.open_mut() else {
        return;
    };
    open.remove_entry(key);
    if facts.visibility == crate::immich_visibility::ImmichVisibility::Locked {
        open.entries.push(&ImmichLockedEntry {
            can_play_video: false,
            live_discovery: live::discovery_hint(&facts.asset, Some(&Value::Null)),
            id: key.asset_id.clone(),
            visibility_action: crate::immich_visibility::hint(&facts.asset, true),
            asset: facts.asset,
        });
    }
}
pub(crate) fn publish_selected_observation(
    model: &mut Model,
    projection: crate::immich_visibility::VerifiedSelectedProjection,
) {
    let key = &projection.facts.key;
    if projection.capability.valid().is_err()
        || !current_open(model).is_some_and(|open| {
            open.grant_id == projection.capability.grant_id
                && open.scene_id == projection.capability.scene_id
        })
        || epoch(&model.immich_locked) != projection.capability.expected
        || !bound(model, &projection.capability.session)
        || key.scope != projection.capability.scope()
        || model.protection.denied.contains(key)
        || model.protected(key)
        || !model.visibility(key).iter().any(|o| {
            o.id == projection.operation_id
                && o.kind
                    == crate::immich_visibility::ImmichVisibilityOperationKind::LockedTransition
                && o.key == *key
                && o.selected_observation.as_ref() == Some(&projection.facts.observation)
        })
    {
        return;
    }
    let original = model
        .record::<crate::immich_visibility::ImmichVisibilityOperation>(&projection.operation_id)
        .iter()
        .find(|operation| operation.id == projection.operation_id)
        .cloned();
    let Some(open) = model.immich_locked.open_mut() else {
        return;
    };
    open.remove_entry(key);
    if projection.facts.observation.visibility == crate::immich_visibility::ImmichVisibility::Locked
    {
        let mut hint = crate::immich_visibility::hint(&projection.facts.asset, true);
        hint.can_lock = false;
        hint.can_show_archive = false;
        hint.can_show_timeline = false;
        if hint.reason.is_none() {
            hint.reason =
                Some(crate::immich_visibility::ImmichVisibilityUnsupportedReason::Unknown);
        }
        if let Some(operation) = original
            && projection.facts.observation.configuration_digest.is_some()
        {
            open.selected_reads.insert(
                key,
                &SelectedReadProof {
                    operation,
                    observation: projection.facts.observation.clone(),
                    grant_id: projection.capability.grant_id.clone(),
                    scene_id: projection.capability.scene_id.clone(),
                    generation: projection.capability.expected,
                    revision: projection.facts.asset.revision.clone(),
                },
            );
        }
        open.entries.push(&ImmichLockedEntry {
            can_play_video: false,
            live_discovery: live::selected_discovery_hint(
                &projection.facts.asset,
                projection.facts.observation.configuration,
            ),
            id: key.asset_id.clone(),
            asset: projection.facts.asset,
            visibility_action: hint,
        });
    }
}
fn clear_visibility_image(model: &mut Model) {
    if let Some(open) = model.immich_locked.open_mut() {
        open.image = None;
        open.pending = None;
    }
}

#[cfg(test)]
mod visibility_deadline_tests {
    use super::*;
    #[test]
    fn expired_visibility_capability_denies_unchanged_generation() {
        let generation = Arc::new(AtomicU64::new(7));
        let now = std::time::Instant::now();
        let make = |hard_deadline, lease_deadline| VisibilitySession {
            projection_generation: Arc::new(AtomicU64::new(0)),
            expected_projection: 0,
            session: DedicatedSession {
                write_contract: None,
                ordinary: Session {
                    ordinary_content_guard: None,
                    ordinary_content_context: None,
                    endpoint: "https://fixture.example/api".into(),
                    key: "key".into(),
                    user_id: "owner".into(),
                    scope: "scope".into(),
                    version: crate::immich::Version {
                        major: 3,
                        minor: 2,
                        patch: 4,
                    },
                },
                token: Secret("token".into()),
            },
            generation: generation.clone(),
            expected: 7,
            grant_id: "grant".into(),
            scene_id: "scene".into(),
            hard_deadline,
            lease_deadline,
        };
        assert!(
            make(
                now.checked_sub(std::time::Duration::from_secs(1))
                    .unwrap_or(now),
                now + std::time::Duration::from_secs(30)
            )
            .valid()
            .is_err()
        );
        assert!(
            make(
                now + std::time::Duration::from_mins(15),
                now.checked_sub(std::time::Duration::from_secs(1))
                    .unwrap_or(now)
            )
            .valid()
            .is_err()
        );
        let expired = make(now, now);
        let mut command = Command::<crate::app::Effect, Event>::new(move |ctx| async move {
            let error = expired.status(&ctx).await.err().unwrap_or_default();
            ctx.send_event(Event::ImmichVisibilityPrepared { result: Err(error) });
        });
        assert_eq!(command.effects().count(), 0);
        assert!(
            command
                .events()
                .any(|event| matches!(event, Event::ImmichVisibilityPrepared { result: Err(_) }))
        );
        assert_eq!(generation.load(Ordering::SeqCst), 7);
    }
}

#[cfg(test)]
mod keyed_visibility_invalidation_tests {
    use super::*;
    #[test]
    fn same_asset_id_in_another_scope_does_not_clear_image_and_pending_is_independent()
    -> Result<(), String> {
        let raw: Asset = serde_json::from_value(serde_json::json!({
            "id":"asset","ownerId":"owner","type":"IMAGE","originalFileName":"a.jpg",
            "checksum":"a".repeat(40),"fileCreatedAt":"2026-01-01T00:00:00Z",
            "fileModifiedAt":"2026-01-01T00:00:00Z","updatedAt":"revision",
            "isFavorite":false,"isOffline":false,"isTrashed":false,
            "visibility":"locked","livePhotoVideoId":null,"stack":null
        }))
        .map_err(|e| e.to_string())?;
        let asset = raw.record("scope-a", None, None);
        let key = asset.key.clone();
        let other_scope = AssetKey {
            scope: "scope-b".into(),
            ..key.clone()
        };
        let mut model = tests::open_model();
        let open = model.immich_locked.open_mut().ok_or("open session")?;
        open.entries.push(&ImmichLockedEntry {
            can_play_video: false,
            live_discovery: live::ImmichLockedLiveDiscovery::Unknown,
            id: key.asset_id.clone(),
            visibility_action: crate::immich_visibility::locked_action(key.clone()),
            asset,
        });
        let image = ImmichLockedImageAccess {
            request_id: "image-request".into(),
            entry_id: key.asset_id.clone(),
            grant_id: "grant".into(),
            scene_id: "scene".into(),
            generation: 1,
            staged_id: "staged".into(),
        };
        open.image = Some(image.clone());
        let ticket = StagedImageTicket {
            request_id: "pending-request".into(),
            scene_id: "scene".into(),
            generation: 1,
            key: other_scope.clone(),
            expected_revision: "revision".into(),
            authority: StagedImageAuthority::ImmichLocked(ImmichLockedImageAuthority {
                entry_id: key.asset_id.clone(),
                grant_id: "grant".into(),
                request: HttpRequest {
                    url: "https://fixture.example/api/assets/asset/thumbnail".into(),
                    method: "GET".into(),
                    headers: std::collections::BTreeMap::new(),
                    body: None,
                    download_path: None,
                    download_byte_limit: None,
                    json_text_response: None,
                    fields: std::collections::BTreeMap::new(),
                    files: vec![],
                    ordinary_content_authorization: None,
                    immich_visibility_authorization: None,
                    immich_archive_authorization: None,
                },
            }),
        };
        open.pending = Some(ticket.clone());
        clear_visibility_key_image(&mut model, &other_scope);
        let open = model.immich_locked.open_mut().ok_or("open session")?;
        assert_eq!(open.image, Some(image));
        assert_eq!(open.entries.len(), 1);
        assert!(open.pending.is_none());
        open.pending = Some(StagedImageTicket {
            key: key.clone(),
            ..ticket
        });
        clear_visibility_key_image(&mut model, &key);
        let open = model.immich_locked.open().ok_or("open session")?;
        assert_eq!(open.entries.len(), 1);
        assert!(open.image.is_none());
        assert!(open.pending.is_none());
        remove_visibility_entry(&mut model, &key);
        assert!(
            model
                .immich_locked
                .open()
                .ok_or("open session")?
                .entries
                .is_empty()
        );
        Ok(())
    }
}
