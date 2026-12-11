use crate::{
    app::{Context, Effect, Event, Model, ShellOperation, io},
    domain::{AssetKey, StoredAsset},
    immich::HttpRequest,
    ordinary_selected::OrdinarySelectedImageKind,
    protection::ProtectedImageKind,
};
use crux_core::Command;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StagedImageTicket {
    #[serde(rename = "requestID")]
    pub request_id: String,
    #[serde(rename = "sceneID")]
    pub scene_id: String,
    pub generation: u64,
    pub key: AssetKey,
    pub expected_revision: String,
    pub authority: StagedImageAuthority,
}

impl std::fmt::Debug for StagedImageTicket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StagedImageTicket([redacted])")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum StagedImageAuthority {
    OrdinarySelected(OrdinarySelectedImageAuthority),
    ImmichLocked(ImmichLockedImageAuthority),
    Protected(ProtectedImageAuthority),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OrdinarySelectedImageAuthority {
    #[serde(rename = "proofID")]
    pub proof_id: String,
    pub kind: OrdinarySelectedImageKind,
    pub request: HttpRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImmichLockedImageAuthority {
    #[serde(rename = "entryID")]
    pub entry_id: String,
    #[serde(rename = "grantID")]
    pub grant_id: String,
    pub request: HttpRequest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProtectedImageAuthority {
    #[serde(rename = "entryID")]
    pub entry_id: String,
    #[serde(rename = "grantID")]
    pub grant_id: String,
    pub kind: ProtectedImageKind,
    pub remote_request: Option<HttpRequest>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum StagedImageAuthorityKind {
    OrdinarySelected,
    ImmichLocked,
    Protected,
}

impl StagedImageAuthority {
    pub(crate) fn kind(&self) -> StagedImageAuthorityKind {
        match self {
            Self::OrdinarySelected(_) => StagedImageAuthorityKind::OrdinarySelected,
            Self::ImmichLocked(_) => StagedImageAuthorityKind::ImmichLocked,
            Self::Protected(_) => StagedImageAuthorityKind::Protected,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum StagedImageReleaseScope {
    OrdinarySelected {
        generation: u64,
    },
    ImmichLocked {
        generation: u64,
    },
    Protected {
        #[serde(rename = "grantID")]
        grant_id: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct StagedImageResult {
    #[serde(rename = "requestID")]
    pub request_id: String,
    #[serde(rename = "stagedID")]
    pub staged_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fresh_apple_asset: Option<StoredAsset>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_access: Option<bool>,
}

impl StagedImageResult {
    pub(crate) fn matches_read(&self, ticket: &StagedImageTicket) -> bool {
        self.request_id == ticket.request_id && !self.staged_id.is_empty()
    }
}

async fn release_one(ctx: &Context, authority: StagedImageAuthorityKind, staged_id: String) {
    let _: Result<serde_json::Value, _> = io(
        ctx,
        ShellOperation::ReleaseStagedImage {
            authority,
            staged_id,
        },
    )
    .await;
}

pub(crate) fn release(
    authority: StagedImageAuthorityKind,
    staged_id: String,
) -> Command<Effect, Event> {
    Command::new(move |ctx| async move { release_one(&ctx, authority, staged_id).await })
}

pub(crate) async fn release_all(ctx: &Context, scope: StagedImageReleaseScope) {
    let _: Result<serde_json::Value, _> =
        io(ctx, ShellOperation::ReleaseAllStagedImages { scope }).await;
}

pub(crate) fn request<F: Future<Output = Option<StagedImageResult>> + Send + 'static>(
    ticket: StagedImageTicket,
    read: impl FnOnce(Context, StagedImageTicket) -> F + Send + 'static,
) -> Command<Effect, Event> {
    Command::new(move |ctx| async move {
        let result = read(ctx.clone(), ticket.clone()).await;
        ctx.send_event(Event::StagedImageRead { ticket, result });
    })
}

fn native_result_has_required_fields(
    ticket: &StagedImageTicket,
    result: &StagedImageResult,
) -> bool {
    ticket.authority.kind() != StagedImageAuthorityKind::Protected || result.full_access.is_some()
}

pub(crate) async fn read<Before>(
    ctx: &Context,
    ticket: &StagedImageTicket,
    before: impl Future<Output = Result<Before, String>>,
    after: impl AsyncFnOnce(Before, &StagedImageResult) -> Result<(), String>,
) -> Option<StagedImageResult> {
    let before = before.await.ok()?;
    let result: StagedImageResult = io(
        ctx,
        ShellOperation::ReadStagedImage {
            ticket: ticket.clone(),
        },
    )
    .await
    .ok()?;
    if !native_result_has_required_fields(ticket, &result) {
        return None;
    }
    if after(before, &result).await.is_err() {
        let authority = ticket.authority.kind();
        if authority != StagedImageAuthorityKind::OrdinarySelected || !result.staged_id.is_empty() {
            release_one(ctx, authority, result.staged_id).await;
        }
        return None;
    }
    Some(result)
}

pub(crate) fn publish<F: Future<Output = bool> + Send + 'static>(
    ticket: StagedImageTicket,
    staged_id: String,
    verify: impl FnOnce(Context, StagedImageTicket, bool) -> F + Send + 'static,
) -> Command<Effect, Event> {
    Command::new(move |ctx| async move {
        let result: Option<StagedImageResult> = io(
            &ctx,
            ShellOperation::PublishStagedImage {
                ticket: ticket.clone(),
                staged_id: staged_id.clone(),
            },
        )
        .await
        .ok();
        let result = if let Some(result) = result
            && native_result_has_required_fields(&ticket, &result)
            && verify(
                ctx.clone(),
                ticket.clone(),
                result.request_id == ticket.request_id && result.staged_id == staged_id,
            )
            .await
        {
            Some(result)
        } else {
            None
        };
        ctx.send_event(Event::StagedImagePublished {
            ticket,
            staged_id,
            result,
        });
    })
}

pub(crate) trait Store {
    fn current(&self, model: &Model, ticket: &StagedImageTicket) -> bool;
    fn valid_result(&self, ticket: &StagedImageTicket, result: &StagedImageResult) -> bool {
        result.request_id == ticket.request_id
    }
    fn publish(
        &self,
        model: &Model,
        ticket: StagedImageTicket,
        staged_id: String,
    ) -> Option<Command<Effect, Event>>;
    fn install(&self, model: &mut Model, ticket: StagedImageTicket, staged_id: String);
    fn read_failed(&self, model: &mut Model, ticket: &StagedImageTicket) -> Command<Effect, Event>;
    fn publish_failed(
        &self,
        model: &mut Model,
        ticket: &StagedImageTicket,
        release: Command<Effect, Event>,
    ) -> Command<Effect, Event>;
}

enum Completion {
    Read(Option<StagedImageResult>),
    Published(String, Option<StagedImageResult>),
}

impl Completion {
    fn finish(
        self,
        store: &impl Store,
        model: &mut Model,
        ticket: StagedImageTicket,
    ) -> Command<Effect, Event> {
        let authority = ticket.authority.kind();
        let current = store.current(model, &ticket);
        match self {
            Self::Read(None) if current => store.read_failed(model, &ticket),
            Self::Read(None) => Command::done(),
            Self::Read(Some(result)) => {
                let id = result.staged_id.clone();
                if current
                    && store.valid_result(&ticket, &result)
                    && let Some(command) = store.publish(model, ticket, id)
                {
                    return command;
                }
                release(authority, result.staged_id)
            }
            Self::Published(staged_id, result) => {
                let accepted = current
                    && result
                        .as_ref()
                        .is_some_and(|r| store.valid_result(&ticket, r));
                let id = result.map_or(staged_id, |r| r.staged_id);
                if accepted {
                    store.install(model, ticket, id);
                    Command::done()
                } else {
                    let release = release(authority, id);
                    if current {
                        store.publish_failed(model, &ticket, release)
                    } else {
                        release
                    }
                }
            }
        }
    }
}

pub(crate) fn update(event: &Event, model: &mut Model) -> Option<Command<Effect, Event>> {
    let (ticket, completion) = match event {
        Event::StagedImageRead { ticket, result } => (ticket, Completion::Read(result.clone())),
        Event::StagedImagePublished {
            ticket,
            staged_id,
            result,
        } => (
            ticket,
            Completion::Published(staged_id.clone(), result.clone()),
        ),
        _ => return None,
    };
    Some(match &ticket.authority {
        StagedImageAuthority::OrdinarySelected(store) => {
            completion.finish(store, model, ticket.clone())
        }
        StagedImageAuthority::ImmichLocked(store) => {
            completion.finish(store, model, ticket.clone())
        }
        StagedImageAuthority::Protected(store) => completion.finish(store, model, ticket.clone()),
    })
}
