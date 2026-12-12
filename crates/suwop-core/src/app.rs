use crux_core::{Command, capability::Operation, command::CommandContext, macros::effect};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    domain::{
        LibrarySnapshot, Provider, ScanAccess, TransferIntent, TransferReceipt, UnifiedPhoto,
    },
    immich::Session,
    transport::HttpRequest,
};

mod event_policy;
mod write_gate;
pub(crate) use event_policy::{MetadataWriteTargets, WorkflowKind};
use event_policy::{OrdinaryAdmission, OrdinaryGeneration};
pub(crate) use write_gate::Gate;
pub use write_gate::{PersistenceUncertainty, WriteGate};

const LIBRARY_UNCERTAIN: &str = "保存状態を先に確認してください。変更は開始しません。";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSettings {
    pub address: String,
    #[serde(rename = "allowHTTP")]
    pub allow_http: bool,
    #[serde(rename = "credentialID")]
    pub credential_id: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SavedLibrary {
    /// An intent save and its readback both failed. This is a process-local
    /// admission fence, never a journal record or data to persist/export.
    #[serde(skip)]
    #[cfg_attr(feature = "swift-schema", schemars(skip))]
    pub metadata_intent_holds: Vec<crate::domain::AssetKey>,
    #[serde(default)]
    pub external_imports: Vec<crate::external_import::ImportJournal>,
    #[serde(default)]
    pub metadata_operations: Vec<crate::metadata::MetadataRecord>,
    #[serde(default)]
    pub immich_live_operations: Vec<crate::immich_live_writes::Batch>,
    #[serde(default)]
    pub immich_live_unstarted_closures: Vec<crate::immich_live_writes::UnstartedClosure>,
    #[serde(default)]
    pub amazon_connection: Option<crate::amazon::Connection>,
    #[serde(default)]
    pub amazon_connections: Vec<crate::amazon::Connection>,
    #[serde(default)]
    pub immich_connections: Vec<crate::connections::ImmichConnection>,
    #[serde(default)]
    pub connection_names: Vec<crate::connections::ConnectionName>,
    #[serde(default)]
    pub amazon_uploads: Vec<crate::amazon::UploadRecord>,
    #[serde(default)]
    pub immich_visibility_operations: Vec<crate::immich_visibility::ImmichVisibilityOperation>,
    #[serde(default)]
    pub protected_entries: Vec<crate::protection::PersistentProtectedEntry>,
    #[serde(default)]
    pub apple_visibility_operations: Vec<crate::apple_visibility::AppleVisibilityOperation>,
    #[serde(default)]
    pub edit_clipboard: Option<crate::editing::EditClipboard>,
    #[serde(default)]
    pub pending_edit_pastes: Vec<crate::editing::PendingEditPaste>,
    pub schema_version: u32,
    pub apple_scope: String,
    pub connection: Option<ConnectionSettings>,
    #[serde(default)]
    pub snapshots: Vec<LibrarySnapshot>,
    #[serde(default)]
    pub receipts: Vec<TransferReceipt>,
    #[serde(default)]
    pub albums: Vec<crate::albums::AlbumSnapshot>,
    #[serde(default)]
    pub pending_uploads: Vec<crate::immich::PendingUpload>,
    #[serde(default)]
    pub upload_intents: Vec<crate::immich::UploadIntent>,
    #[serde(default)]
    pub trash: Option<crate::trash::TrashSnapshot>,
    #[serde(default)]
    pub pending_trash: Vec<crate::trash::TrashOperation>,
    #[serde(default)]
    pub pending_apple_trash: Vec<crate::trash::AppleTrashOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum ShellOperation {
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ReadStagedImage {
        ticket: crate::staged_image::StagedImageTicket,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PublishStagedImage {
        ticket: crate::staged_image::StagedImageTicket,
        #[serde(rename = "stagedID")]
        staged_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseStagedImage {
        authority: crate::staged_image::StagedImageAuthorityKind,
        #[serde(rename = "stagedID")]
        staged_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseAllStagedImages {
        scope: crate::staged_image::StagedImageReleaseScope,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ReadOrdinaryLivePairImage {
        ticket: crate::immich_live_writes::ordinary_images::PairImageTicket,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PublishOrdinaryLivePairImage {
        ticket: crate::immich_live_writes::ordinary_images::PairImageTicket,
        #[serde(rename = "stagedID")]
        staged_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseOrdinaryLivePairImage {
        #[serde(rename = "ownerID")]
        owner_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmImmichLiveKeep {
        prompt: crate::immich_live_writes::LiveKeepPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    BeginOrdinaryLivePairRead {
        #[serde(rename = "scopeID")]
        scope_id: String,
        keys: Vec<crate::domain::AssetKey>,
        workspace: String,
        presentation: crate::immich_live_writes::ordinary::PairPresentation,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    OrdinaryLivePairReadHttp {
        #[serde(rename = "scopeID")]
        scope_id: String,
        request: crate::immich::HttpRequest,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PlayOrdinaryLivePairRead {
        #[serde(rename = "scopeID")]
        scope_id: String,
        plan: crate::media::PlaybackPlan,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    EndOrdinaryLivePairRead {
        #[serde(rename = "scopeID")]
        scope_id: String,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AmazonHttp { request: crate::amazon::Request },
    /// Upload POST only. Returns `AmazonUploadSubmission`.
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AmazonUpload { request: crate::amazon::Request },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AmazonHashFile { path: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    RemoveAmazonCredential { account: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmImmichArchive {
        prompt: crate::immich_archive::ImmichArchivePrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmImmichVisibility {
        prompt: crate::immich_visibility::ImmichVisibilityPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    InspectImmichLockedMediaStorage {
        inspection: crate::immich_locked::media::LockedMediaInspection,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    RenewImmichLockedMediaAcquisition {
        ticket: crate::immich_locked::media::LockedMediaTicket,
        #[serde(rename = "previousLeaseID")]
        previous_lease_id: u64,
        lease: crate::immich_locked::video::ImmichLockedVideoAcquisitionLease,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ScheduleImmichLockedMediaAcquisitionExpiry {
        pending: crate::immich_locked::media::LockedMediaPending,
        lease: crate::immich_locked::video::ImmichLockedVideoAcquisitionLease,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    QuiesceImmichLockedMedia {
        key: crate::domain::AssetKey,
        owner: crate::immich_locked::media::LockedMediaQuiescence,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseImmichLockedMediaGeneration {
        kind: crate::immich_locked::media::LockedMediaKind,
        generation: u64,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ReadImmichLockedLiveMember {
        read: Box<crate::immich_locked::live::ImmichLockedLiveRead>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PrepareImmichLockedLive {
        ticket: Box<crate::immich_locked::live::ImmichLockedLiveTicket>,
        originals: [crate::immich_locked::live::ImmichLockedLiveOriginal; 2],
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PublishImmichLockedLive {
        ticket: Box<crate::immich_locked::live::ImmichLockedLiveTicket>,
        publication: crate::immich_locked::live::ImmichLockedLivePublication,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseImmichLockedLive {
        pending: crate::immich_locked::live::ImmichLockedLivePending,
        #[serde(rename = "pairLeaseID")]
        pair_lease_id: Option<String>,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    CapturePrivateMediaBatch {
        keys: Vec<crate::domain::AssetKey>,
        #[serde(rename = "captureID")]
        capture_id: String,
        #[serde(rename = "intentDigest")]
        intent_digest: String,
        #[serde(rename = "livePending")]
        live_pending: Vec<crate::immich_locked::live::ImmichLockedLivePending>,
        #[serde(rename = "videoPending")]
        video_pending: Vec<crate::immich_locked::video::ImmichLockedVideoPending>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    DrainCapturedPrivateMediaBatch {
        keys: Vec<crate::domain::AssetKey>,
        #[serde(rename = "captureID")]
        capture_id: String,
        #[serde(rename = "intentDigest")]
        intent_digest: String,
        #[serde(rename = "cancelBeforeCapture")]
        cancel_before_capture: bool,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
        #[serde(rename = "livePending")]
        live_pending: Vec<crate::immich_locked::live::ImmichLockedLivePending>,
        #[serde(rename = "videoPending")]
        video_pending: Vec<crate::immich_locked::video::ImmichLockedVideoPending>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    CapturePrivateMediaKey {
        key: crate::domain::AssetKey,
        #[serde(rename = "captureID")]
        capture_id: String,
        #[serde(rename = "livePending")]
        live_pending: Vec<crate::immich_locked::live::ImmichLockedLivePending>,
        #[serde(rename = "videoPending")]
        video_pending: Vec<crate::immich_locked::video::ImmichLockedVideoPending>,
    },
    /// Cleanup only: drains the immutable process-wide owner snapshot, not a fresh key selection.
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    DrainCapturedPrivateMedia {
        #[serde(rename = "captureID")]
        capture_id: String,
        #[serde(rename = "cancelBeforeCapture")]
        cancel_before_capture: bool,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
        key: crate::domain::AssetKey,
        #[serde(rename = "livePending")]
        live_pending: Vec<crate::immich_locked::live::ImmichLockedLivePending>,
        #[serde(rename = "videoPending")]
        video_pending: Vec<crate::immich_locked::video::ImmichLockedVideoPending>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ReadImmichLockedVideo {
        ticket: crate::immich_locked::video::ImmichLockedVideoTicket,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PrepareImmichLockedVideo {
        ticket: crate::immich_locked::video::ImmichLockedVideoTicket,
        #[serde(rename = "stagedID")]
        staged_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    RetireImmichLockedVideoPending {
        pending: crate::immich_locked::video::ImmichLockedVideoPending,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseImmichLockedVideo {
        pending: crate::immich_locked::video::ImmichLockedVideoPending,
        #[serde(rename = "leaseID")]
        lease_id: String,
        #[serde(rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ScheduleImmichLockedExpiry {
        #[serde(rename = "grantID")]
        grant_id: String,
        generation: u64,
        #[serde(rename = "leaseID")]
        lease_id: u64,
        milliseconds: u32,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ScheduleImmichLockedCheck {
        #[serde(rename = "grantID")]
        grant_id: String,
        generation: u64,
        #[serde(rename = "leaseID")]
        lease_id: u64,
        milliseconds: u32,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AuthenticateProtected {
        challenge: crate::protection::ProtectedChallenge,
    },

    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleVisibilityInspect {
        scope: String,
        keys: Vec<crate::domain::AssetKey>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmAppleVisibility {
        prompt: crate::apple_visibility::AppleVisibilityPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    AppleVisibilityApply {
        request: crate::apple_visibility::AppleVisibilityApply,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmPasteEdits {
        prompt: crate::editing::PasteEditsPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleEditInspect { asset: crate::domain::StoredAsset },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmImmichLivePlacement {
        prompt: crate::immich_live_writes::LivePlacementPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    RandomId,
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    Wait { milliseconds: u32 },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmUploadResume {
        prompt: crate::immich::UploadResumePrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmAppleTrash {
        prompt: crate::trash::AppleTrashPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    AppleTrashApply {
        assets: Vec<crate::domain::StoredAsset>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleTrashInspect {
        scope: String,
        keys: Vec<crate::domain::AssetKey>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmTrash { prompt: crate::trash::TrashPrompt },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmForgetUpload {
        prompt: crate::immich::UploadForgetPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmForgetUploadIntent {
        prompt: crate::immich::UploadIntentForgetPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ReadCredential { account: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    SaveCredential { account: String, key: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    RemoveCredential { account: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    StageImportFiles {
        operation: String,
        files: Vec<crate::sharing::ShareFile>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ResolveImportResource {
        operation: String,
        resource: crate::external_import::StagedResource,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    ReleaseImportStaging { operation: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleImportStaged {
        operation: String,
        item: crate::external_import::ImportItem,
        scope: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleImportReadback {
        operation: String,
        item_id: String,
        keys: Vec<crate::domain::AssetKey>,
        directory: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    SharingWorkspace { id: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    Workspace { id: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    Cleanup { path: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    CopyFile { source: String, destination: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ShareFiles(crate::sharing::SharePresentation),
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PlayMedia { plan: crate::media::PlaybackPlan },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleMetadataBatchVerified {
        members: Vec<crate::metadata::AppleMetadataMember>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleMetadataObserve { keys: Vec<crate::domain::AssetKey> },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleCollectionEdit {
        scope: String,
        edit: crate::albums::CollectionEdit,
        expected: crate::albums::AlbumSnapshot,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleScan {
        scope: String,
        permission: bool,
        #[serde(
            rename = "previewLimit",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        preview_limit: Option<u32>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleExport {
        keys: Vec<crate::domain::AssetKey>,
        directory: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PrepareCurrentLive {
        files: Vec<crate::sharing::CurrentMediaFile>,
        directory: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    PrepareCurrentMovie {
        path: String,
        directory: String,
        #[serde(rename = "removeLocation")]
        remove_location: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    InspectCurrentMediaFile {
        path: String,
        role: crate::domain::ResourceRole,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleCurrentMedia {
        asset: crate::domain::StoredAsset,
        directory: String,
        #[serde(rename = "removeLocation")]
        remove_location: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleCurrentImage {
        asset: crate::domain::StoredAsset,
        directory: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    InspectCurrentImage { path: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    InspectImageEncoding { path: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    RenderCurrentImage {
        path: String,
        destination: String,
        plan: crate::sharing::CurrentImageRenderPlan,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleImport(crate::domain::AppleImportPlan),
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleTrash {
        assets: Vec<crate::domain::StoredAsset>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleFavorite {
        expected: Vec<crate::apple_write::AppleFavoriteWitness>,
        value: bool,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleEditOpen {
        asset: crate::domain::StoredAsset,
        directory: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    EditImage {
        key: crate::domain::AssetKey,
        presentation: crate::editing::ImageEditPresentation,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleEditSave {
        token: String,
        asset: crate::domain::StoredAsset,
        plan: crate::editing::ImageRenderPlan,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    AppleEditClose { token: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleReversionInspect { asset: crate::domain::StoredAsset },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ConfirmReversion {
        prompt: crate::editing::ReversionPrompt,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleRevert {
        asset: crate::domain::StoredAsset,
        directory: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleAlbums { scope: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleAlbumCreate { scope: String, title: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleAlbumEdit {
        key: crate::albums::AlbumKey,
        edit: crate::albums::AlbumEdit,
        #[serde(rename = "expectedMembership")]
        expected_membership: Option<crate::albums::AlbumMembershipExpectation>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ImportHttp { request: HttpRequest },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    Http(HttpRequest),
    /// A prepared source deletion. Native execution must recheck the original
    /// workflow context and submit under the shared revocation gate.
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    HttpDeletion(HttpRequest),
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    HashFile { path: String },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(
    tag = "type",
    content = "data",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum ShellFailure {
    Cancelled,
    Failed(String),
}
impl From<String> for ShellFailure {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}
impl From<&str> for ShellFailure {
    fn from(message: &str) -> Self {
        Self::Failed(message.into())
    }
}
impl From<ShellFailure> for String {
    fn from(failure: ShellFailure) -> Self {
        match failure {
            ShellFailure::Cancelled => "処理を中止しました。".into(),
            ShellFailure::Failed(message) => message,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
pub struct ShellResponse {
    pub value: Option<Value>,
    pub error: Option<ShellFailure>,
}
impl Operation for ShellOperation {
    type Output = ShellResponse;
}
#[effect(typegen)]
pub enum Effect {
    Io(ShellOperation),
}
pub type Context = CommandContext<Effect, Event>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum SceneSubsystem {
    Protected,
    ImmichLocked,
    ImmichArchive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    RequestOrdinaryLivePairImage {
        #[serde(rename = "parentKey")]
        parent_key: crate::domain::AssetKey,
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        kind: crate::ordinary_selected::OrdinarySelectedImageKind,
    },
    CancelOrdinaryLivePairImage {
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: Option<String>,
    },
    #[serde(skip)]
    OrdinaryLivePairImageCompleted {
        completion: crate::immich_live_writes::ordinary_images::Completion,
    },
    RefreshOrdinaryLivePairs {
        #[serde(rename = "requestID")]
        request_id: String,
    },
    PrepareImmichLiveResourcePlacements {
        parents: Vec<crate::domain::AssetKey>,
        destinations: Vec<crate::immich_live_writes::LiveResourceDestination>,
        #[serde(rename = "batchID")]
        batch_id: String,
        #[serde(rename = "predecessorBatchID")]
        predecessor_batch_id: Option<String>,
        #[serde(rename = "supersedesStepIDs")]
        supersedes_step_ids: Vec<String>,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    InspectImmichLivePlacement {
        #[serde(rename = "batchID")]
        batch_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    KeepImmichLivePlacement {
        #[serde(rename = "batchID")]
        batch_id: String,
        #[serde(rename = "closureID")]
        closure_id: String,
        #[serde(rename = "stepIDs")]
        step_ids: Vec<String>,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    #[serde(skip)]
    ImmichLiveRecoveryCompleted {
        completion: crate::immich_live_writes::runtime::recovery::Completion,
    },
    RefreshOrdinaryLivePair {
        #[serde(rename = "parentKey")]
        parent_key: crate::domain::AssetKey,
        #[serde(rename = "requestID")]
        request_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-session-drain" = "independent")))]
    PlayOrdinaryLivePair {
        #[serde(rename = "parentKey")]
        parent_key: crate::domain::AssetKey,
        #[serde(rename = "requestID")]
        request_id: String,
    },
    CancelOrdinaryLivePair {
        #[serde(rename = "requestID")]
        request_id: String,
    },
    RetryOrdinaryLivePairCleanup {
        #[serde(rename = "requestID")]
        request_id: String,
    },
    #[serde(skip)]
    OrdinaryLivePairCompleted {
        completion: crate::immich_live_writes::ordinary_runtime::Completion,
    },
    ConfigureAmazon {
        credential_id: String,
        now: f64,
    },
    DisconnectAmazon,
    AddAmazonConnection {
        credential_id: String,
        now: f64,
    },
    ActivateAmazonConnection {
        scope: String,
    },
    ReconnectAmazonConnection {
        scope: String,
        credential_id: String,
        now: f64,
    },
    DisconnectAmazonConnection {
        scope: String,
    },
    SetConnectionName {
        destination: crate::browser::GalleryDestinationKey,
        name: String,
    },
    CopyToConnection {
        keys: Vec<crate::domain::AssetKey>,
        destination: crate::browser::GalleryDestinationKey,
        intent: TransferIntent,
        id: String,
        now: f64,
    },
    ResolveAmazonUploads {
        id: String,
    },
    CopyTo {
        keys: Vec<crate::domain::AssetKey>,
        destination: Provider,
        intent: TransferIntent,
        id: String,
        now: f64,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-session-drain" = "independent")))]
    InspectImmichLiveResources {
        #[serde(rename = "parentKey")]
        parent_key: crate::domain::AssetKey,
        #[serde(rename = "requestID")]
        request_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    #[serde(skip)]
    ImmichLiveResourcesInspected {
        completion: crate::immich_live_resources::Completion,
    },
    RefreshImmichLocked {
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    #[serde(skip)]
    ImmichLockedRefreshed {
        generation: u64,
        refresh_id: u64,
        result: Result<(crate::immich_locked::LockedEntries, std::time::Instant), String>,
    },
    PrepareImmichArchive {
        key: crate::domain::AssetKey,
        to: crate::immich_archive::ImmichArchiveDestination,
        #[serde(rename = "operationID")]
        operation_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    InspectImmichArchive {
        #[serde(rename = "recordID")]
        record_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    RecoverImmichArchiveState {
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    OpenImmichArchive {
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    CloseImmichArchive {
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    PrepareImmichLivePlacement {
        parents: Vec<crate::domain::AssetKey>,
        destination: crate::immich_live_writes::LivePlacementDestination,
        #[serde(rename = "batchID")]
        batch_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    RetryImmichLiveCleanup {
        #[serde(rename = "captureID")]
        capture_id: String,
    },
    #[serde(skip)]
    ImmichLivePlacementCompleted {
        completion: crate::immich_live_writes::runtime::Completion,
    },
    PrepareImmichVisibility {
        key: crate::domain::AssetKey,
        to: crate::immich_visibility::ImmichVisibility,
        #[serde(rename = "operationID")]
        operation_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    InspectImmichVisibility {
        #[serde(rename = "recordID")]
        record_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    RecoverImmichVisibilityState {
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    OpenImmichLocked {
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        email: crate::immich_locked::Secret,
        password: crate::immich_locked::Secret,
        #[serde(rename = "pinCode")]
        pin_code: crate::immich_locked::Secret,
    },
    CloseImmichLocked,
    SceneChanged {
        subsystem: SceneSubsystem,
        #[serde(rename = "sceneID")]
        scene_id: String,
        phase: crate::protection::ProtectionScenePhase,
    },
    #[serde(skip)]
    StagedImageRead {
        ticket: crate::staged_image::StagedImageTicket,
        result: Option<crate::staged_image::StagedImageResult>,
    },
    #[serde(skip)]
    StagedImagePublished {
        ticket: crate::staged_image::StagedImageTicket,
        staged_id: String,
        result: Option<crate::staged_image::StagedImageResult>,
    },
    RequestOrdinarySelectedImage {
        key: crate::domain::AssetKey,
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        kind: crate::ordinary_selected::OrdinarySelectedImageKind,
    },
    CancelOrdinarySelectedImage {
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
    },
    CloseOrdinarySelectedScene {
        #[serde(rename = "sceneID")]
        scene_id: String,
    },
    #[serde(skip)]
    OrdinarySelectedRefreshFinished {
        result: Box<crate::workflow::Outcome>,
        expected_generation: u64,
        refresh_id: u64,
        origin: crate::ordinary_selected::RefreshOrigin,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-session-drain" = "independent")))]
    RequestImmichLockedLive {
        #[serde(rename = "planID")]
        plan_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-session-drain" = "independent")))]
    RetryPrivateMediaCleanup {
        #[serde(rename = "recoveryID")]
        recovery_id: String,
        #[serde(rename = "expectedAttempt")]
        expected_attempt: u64,
    },
    #[serde(skip)]
    PrivateMediaVideoCleanupCompleted {
        completion: crate::immich_locked::video::CleanupCompletion,
    },
    StopImmichLockedLive {
        #[serde(rename = "requestID")]
        request_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(default, rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    ExpireImmichLockedLiveAcquisition {
        #[serde(rename = "requestID")]
        request_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
        generation: u64,
        #[serde(rename = "leaseID")]
        lease_id: u64,
    },
    #[serde(skip)]
    ImmichLockedLiveCompleted {
        completion: Box<crate::immich_locked::live::Completion>,
    },
    #[serde(skip)]
    ImmichLockedLiveHeartbeat {
        completion: Box<crate::immich_locked::live::HeartbeatCompletion>,
    },
    #[serde(skip)]
    ImmichLockedLiveRenewed {
        completion: Box<crate::immich_locked::live::RenewalCompletion>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-session-drain" = "independent")))]
    RequestImmichLockedVideo {
        #[serde(rename = "entryID")]
        entry_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
    },
    ExpireImmichLockedVideoAcquisition {
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        generation: u64,
        #[serde(rename = "leaseID")]
        lease_id: u64,
    },
    #[serde(skip)]
    ImmichLockedVideoRenewalAcknowledged {
        pending: crate::immich_locked::video::ImmichLockedVideoPending,
        #[serde(rename = "stagedID")]
        staged_id: String,
        previous_lease_id: u64,
        lease_id: u64,
        result: Result<crate::immich_locked::video::ImmichLockedVideoAcquisitionRenewed, String>,
    },
    StopImmichLockedVideo {
        #[serde(rename = "sceneID")]
        scene_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        #[serde(default, rename = "retryCleanup")]
        retry_cleanup: bool,
    },
    #[serde(skip)]
    ImmichLockedVideoPlanned {
        acquisition: crate::immich_locked::video::VideoAcquisition,
        storage: Result<
            (
                crate::immich_locked::video::ImmichLockedVideoStorageFacts,
                Option<u64>,
            ),
            String,
        >,
    },
    #[serde(skip)]
    ImmichLockedVideoRead {
        acquisition: crate::immich_locked::video::VideoAcquisition,
        ticket: Box<crate::immich_locked::video::ImmichLockedVideoTicket>,
        result: Result<crate::immich_locked::video::ImmichLockedVideoResult, String>,
    },
    #[serde(skip)]
    ImmichLockedVideoPrepared {
        acquisition_lease_id: u64,
        ticket: crate::immich_locked::video::ImmichLockedVideoTicket,
        approved: bool,
    },
    RequestImmichLockedImage {
        #[serde(rename = "entryID")]
        entry_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
    },
    ExpireImmichLocked {
        #[serde(rename = "grantID")]
        grant_id: String,
        generation: u64,
        #[serde(rename = "leaseID")]
        lease_id: u64,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-session-drain" = "independentWithMedia")))]
    CheckImmichLockedSession {
        #[serde(rename = "grantID")]
        grant_id: String,
        generation: u64,
        #[serde(rename = "leaseID")]
        lease_id: u64,
    },
    #[serde(skip)]
    ImmichLockedOpened {
        generation: u64,
        result: Result<crate::immich_locked::OpenedSession, crate::immich_locked::OpenFailure>,
    },
    #[serde(skip)]
    ImmichLockedClosed {
        generation: u64,
        confirmed: bool,
    },
    #[serde(skip)]
    ImmichLockedChecked {
        grant_id: String,
        generation: u64,
        lease_id: u64,
        result: Option<std::time::Instant>,
        video: Option<crate::immich_locked::video::VideoHeartbeat>,
        live: Option<Box<crate::immich_locked::live::HeartbeatCompletion>>,
    },
    BeginProtectedAccess {
        #[serde(rename = "challengeID")]
        challenge_id: String,
        #[serde(rename = "sceneID")]
        scene_id: String,
        purpose: crate::protection::ProtectedPurpose,
    },
    LockProtectedAccess,
    ReconcileProtectedState {
        #[serde(rename = "grantID")]
        grant_id: String,
    },
    #[serde(skip)]
    ProtectedReconciled {
        state: Option<SavedLibrary>,
    },
    ProtectPhotos {
        keys: Vec<crate::domain::AssetKey>,
        #[serde(rename = "operationID")]
        operation_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
    },
    UnprotectPhotos {
        ids: Vec<String>,
        #[serde(rename = "operationID")]
        operation_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
    },
    RequestProtectedImage {
        #[serde(rename = "entryID")]
        entry_id: String,
        #[serde(rename = "grantID")]
        grant_id: String,
        #[serde(rename = "requestID")]
        request_id: String,
        kind: crate::protection::ProtectedImageKind,
    },
    #[serde(skip)]
    ProtectedAuthCompleted {
        challenge: crate::protection::ProtectedChallenge,
        result: Option<crate::protection::ProtectedAuthResult>,
    },
    #[serde(skip)]
    ProtectedPersisted {
        state: SavedLibrary,
        keys: Vec<crate::domain::AssetKey>,
        outcome: crate::protection::ProtectedPersistOutcome,
    },

    HideApple {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
    },
    UnhideApple {
        #[serde(rename = "recordID")]
        record_id: String,
        id: String,
    },
    InspectAppleVisibility {
        #[serde(rename = "recordID")]
        record_id: String,
    },
    CopyPhotoEdits {
        key: crate::domain::AssetKey,
        options: crate::editing::EditCopyOptions,
        id: String,
    },
    PastePhotoEdits {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
    },
    PasteSelectedPhotoEdits {
        anchors: Vec<crate::domain::AssetKey>,
        id: String,
    },
    ResolveEditPaste {
        key: crate::domain::AssetKey,
        id: String,
    },
    ChoosePreview {
        anchor: crate::domain::AssetKey,
        key: crate::domain::AssetKey,
    },
    EditImage {
        key: crate::domain::AssetKey,
        id: String,
    },
    RevertImage {
        key: crate::domain::AssetKey,
        id: String,
    },
    EditMetadata {
        keys: Vec<crate::domain::AssetKey>,
        edit: crate::metadata::MetadataEdit,
        id: String,
    },
    InspectMetadata {
        #[serde(rename = "operationID")]
        operation_id: String,
    },
    RestoreMetadata {
        id: String,
        #[serde(rename = "operationID")]
        operation_id: String,
        original: bool,
    },
    EditCollection {
        provider: Provider,
        edit: crate::albums::CollectionEdit,
    },
    Play {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
    },
    Share {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
    },
    InspectImport {
        id: String,
    },
    ImportStaged {
        id: String,
        destination: Provider,
        items: Vec<crate::external_import::ImportItem>,
        now: f64,
    },
    Duplicate {
        keys: Vec<crate::domain::AssetKey>,
        destination: Provider,
        current: bool,
        id: String,
        now: f64,
    },
    ShareCurrentImages {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
        #[serde(rename = "removeLocation")]
        remove_location: bool,
    },
    ShareCurrentImage {
        key: crate::domain::AssetKey,
        id: String,
    },
    RefreshAlbums,
    RefreshTrash {
        now: f64,
    },
    TrashApple {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
    },
    ResolveAppleTrash {
        id: String,
    },
    ChangeTrash {
        keys: Vec<crate::domain::AssetKey>,
        action: crate::trash::TrashAction,
        id: String,
    },
    ResolveTrash {
        id: String,
    },
    CreateAlbum {
        provider: Provider,
        title: String,
    },
    EditAlbum {
        key: crate::albums::AlbumKey,
        edit: crate::albums::AlbumEdit,
    },
    BrowseAlbumCandidates {
        key: Option<crate::albums::AlbumKey>,
    },
    ToggleGalleryPhoto {
        #[serde(rename = "photoID")]
        photo_id: String,
    },
    SelectGalleryPhotos {
        #[serde(rename = "photoIDs")]
        photo_ids: Vec<String>,
        selected: bool,
    },
    ClearGallerySelection,
    BrowseOrganizationPeople,
    #[serde(skip)]
    OrganizationPeopleFinished {
        request: u64,
        result: Result<crate::organization_people::ResultData, String>,
    },
    EndOrganizationBrowse,
    BrowseOrganization {
        reference: crate::organization::OrganizationDate,
    },
    Browse {
        options: crate::browser::BrowserOptions,
    },
    SetFavorite {
        keys: Vec<crate::domain::AssetKey>,
        value: bool,
        #[serde(default, rename = "expectedApple")]
        expected_apple: Vec<crate::apple_write::AppleFavoriteWitness>,
    },
    Initialize {
        scope: String,
    },
    Refresh {
        permission: bool,
        now: f64,
    },
    Configure {
        address: String,
        key: crate::immich_locked::Secret,
        #[serde(rename = "allowHTTP")]
        allow_http: bool,
        id: String,
        now: f64,
    },
    Disconnect,
    AddImmichConnection {
        settings: ConnectionSettings,
        key: crate::immich_locked::Secret,
        now: f64,
    },
    ActivateImmichConnection {
        scope: String,
    },
    DisconnectImmichConnection {
        scope: String,
    },
    Index {
        id: String,
    },
    Copy {
        keys: Vec<crate::domain::AssetKey>,
        intent: TransferIntent,
        id: String,
        now: f64,
    },
    ForgetUploadRecord {
        key: crate::domain::AssetKey,
    },
    ForgetUploadIntent {
        scope: String,
        token: String,
    },
    CompleteMove {
        id: String,
        workspace: String,
    },
    AppleChanged,
    #[serde(skip)]
    PrivateMediaKeyCaptured {
        completion: crate::private_media_capture::Completion,
    },
    #[serde(skip)]
    ImmichVisibilityPrepared {
        result: Result<crate::immich_visibility::PreparedVisibility, String>,
    },
    #[serde(skip)]
    ImmichVisibilityFinished {
        result: crate::immich_visibility::VisibilityCompletion,
    },
    #[serde(skip)]
    FetchProgress {
        status: String,
    },
    #[serde(skip)]
    AppleScanPreview {
        preview: Option<AppleScanPreview>,
    },
    #[serde(skip)]
    Progress {
        state: SavedLibrary,
        session: Option<Session>,
        status: String,
        clear_count_progress: bool,
    },
    #[serde(skip)]
    Finished {
        state: SavedLibrary,
        session: Option<Session>,
        status: String,
        error: Option<String>,
        preview_to_select: Option<crate::domain::AssetKey>,
    },
}
#[derive(Debug, Clone)]
pub struct AppleScanPreview {
    pub(crate) snapshot: LibrarySnapshot,
    pub(crate) apple_generation: u64,
    pub(crate) ordinary_generation: u64,
}

#[derive(Debug)]
pub struct Model {
    pub catalog: std::sync::Arc<suwop_catalog::Catalog>,
    pub access: crate::session::SessionAccess,
    pub ordinary_live_images: crate::immich_live_writes::ordinary_images::State,
    pub ordinary_live: crate::immich_live_writes::ordinary_runtime::State,
    pub live_placement: crate::immich_live_writes::runtime::State,
    pub private_media_capture: crate::private_media_capture::State,
    pub immich_live_resources: crate::immich_live_resources::LiveResourcesModel,
    pub ordinary_selected: crate::ordinary_selected::OrdinarySelectedModel,
    pub immich_archive: crate::immich_archive::ImmichArchiveModel,
    pub immich_visibility: crate::immich_visibility::ImmichVisibilityModel,
    pub immich_durable: crate::immich_visibility::DurableOperationModel,
    pub security_revision: i64,
    pub ordinary_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub immich_locked: crate::immich_locked::ImmichLockedModel,
    pub protection: crate::protection::ProtectionModel,
    pub persistence_uncertainties: WriteGate,
    /// Observation-only token shared with in-flight workflows; never persisted.
    pub apple_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// A provisional native scan is only used by read projections.
    pub apple_scan_preview: Option<AppleScanPreview>,
    pub album_candidate_key: Option<crate::albums::AlbumKey>,
    pub organization_people: crate::organization_people::PeopleState,
    pub organization_reference: Option<crate::organization::OrganizationDate>,
    pub organization_error: Option<String>,
    pub browser: crate::browser::BrowserOptions,
    pub state: SavedLibrary,
    pub session: Option<Session>,
    pub busy: bool,
    pub ready: bool,
    pub status: String,
    pub fetch_status: Option<String>,
    pub error: Option<String>,
    pub changed_during_work: bool,
}
impl Default for Model {
    fn default() -> Self {
        Self::with_catalog(crate::session::temporary_catalog())
    }
}
impl Model {
    #[must_use]
    pub fn with_catalog(catalog: std::sync::Arc<suwop_catalog::Catalog>) -> Self {
        use crate::journal_store::SessionFences;
        use suwop_catalog::fences::FenceKind;
        let mut model = Self {
            catalog,
            access: crate::session::SessionAccess::default(),
            ordinary_live_images: crate::immich_live_writes::ordinary_images::State::default(),
            ordinary_live: crate::immich_live_writes::ordinary_runtime::State::default(),
            live_placement: crate::immich_live_writes::runtime::State::default(),
            private_media_capture: crate::private_media_capture::State::default(),
            immich_live_resources: crate::immich_live_resources::LiveResourcesModel::default(),
            ordinary_selected: crate::ordinary_selected::OrdinarySelectedModel::default(),
            immich_archive: crate::immich_archive::ImmichArchiveModel::default(),
            immich_visibility: crate::immich_visibility::ImmichVisibilityModel::default(),
            immich_durable: crate::immich_visibility::DurableOperationModel::default(),
            security_revision: 0,
            ordinary_generation: std::sync::Arc::default(),
            immich_locked: crate::immich_locked::ImmichLockedModel::default(),
            protection: crate::protection::ProtectionModel::default(),
            persistence_uncertainties: WriteGate::default(),
            apple_generation: std::sync::Arc::default(),
            apple_scan_preview: None,
            album_candidate_key: None,
            organization_people: crate::organization_people::PeopleState::default(),
            organization_reference: None,
            organization_error: None,
            browser: crate::browser::BrowserOptions::default(),
            state: SavedLibrary::default(),
            session: None,
            busy: false,
            ready: false,
            status: String::new(),
            fetch_status: None,
            error: None,
            changed_during_work: false,
        };
        let fences = |kind| SessionFences::new(&model.catalog, kind, &model.access);
        model.protection.denied = fences(FenceKind::AppProtected);
        model.immich_visibility.denied = fences(FenceKind::ImmichVisibility);
        model.live_placement.held = fences(FenceKind::LiveHeld);
        model
    }
    pub(crate) fn write_gate(&self) -> &WriteGate {
        &self.persistence_uncertainties
    }

    pub fn set_persistence_uncertain(&mut self, reason: PersistenceUncertainty, uncertain: bool) {
        self.persistence_uncertainties.set(reason, uncertain);
    }

    pub(crate) fn current_apple_scan_preview(&self) -> Option<&LibrarySnapshot> {
        use std::sync::atomic::Ordering;
        let preview = self.apple_scan_preview.as_ref()?;
        (self.busy
            && !self.write_gate().blocks(Gate::AppleScanPreview)
            && preview.apple_generation == self.apple_generation.load(Ordering::Relaxed)
            && preview.ordinary_generation == self.ordinary_generation.load(Ordering::SeqCst))
        .then_some(&preview.snapshot)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum LibraryReadiness {
    NotReady,
    Ready,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ViewModel {
    pub library_readiness: LibraryReadiness,
    pub content_change_independent_providers: Vec<crate::domain::Provider>,
    pub transfer_targets: Vec<crate::transfer_presentation::TransferTarget>,
    pub move_sources:
        std::collections::BTreeMap<String, Vec<crate::browser::GalleryDestinationKey>>,
    pub import_notices: Vec<crate::external_import::ImportNotice>,
    pub external_imports: Vec<crate::external_import::ImportJournal>,
    pub metadata_restore_availability: Vec<crate::metadata::MetadataRestoreAvailability>,
    pub metadata_operations: Vec<crate::metadata::MetadataRecord>,
    pub ordinary_live_image_pending:
        Vec<crate::immich_live_writes::ordinary_images::PairImagePending>,
    pub ordinary_live_images: Vec<crate::immich_live_writes::ordinary_images::PairImageAccess>,
    pub live_placement_cleanup: Option<crate::immich_live_writes::LivePlacementCleanup>,
    pub ordinary_live_progress:
        Option<crate::immich_live_writes::ordinary_runtime::OrdinaryLiveReadProgress>,
    pub live_placement_candidates: Vec<crate::domain::AssetKey>,
    pub ordinary_live_actions:
        Vec<crate::immich_live_writes::ordinary_runtime::OrdinaryLivePairAction>,
    pub live_placement_history: crate::immich_live_writes::LivePlacementHistory,
    pub live_keep_prompt: Option<crate::immich_live_writes::LiveKeepPrompt>,
    pub ordinary_live_pairs: Vec<crate::immich_live_writes::ordinary::PairPresentation>,
    pub live_placement_prompt: Option<crate::immich_live_writes::LivePlacementPrompt>,
    pub private_media_cleanup: Vec<crate::private_media_cleanup::PrivateMediaCleanupView>,
    pub immich_live_resources: Option<crate::immich_live_resources::ImmichLiveResourcesView>,
    pub ordinary_selected_presentation: Vec<crate::ordinary_selected::OrdinarySelectedPresentation>,
    pub ordinary_selected_pending: Vec<crate::ordinary_selected::OrdinarySelectedImageRequest>,
    pub ordinary_selected_images: Vec<crate::ordinary_selected::OrdinarySelectedImageAccess>,
    pub ordinary_selected_generation: u64,
    pub immich_archive_view: crate::immich_archive::ImmichArchiveView,
    pub immich_archive_actions: Vec<crate::immich_archive::ImmichArchiveActionHint>,
    pub ordinary_content_keys: Vec<crate::domain::AssetKey>,
    pub private_content_revision: String,
    pub immich_visibility_actions: Vec<crate::immich_visibility::ImmichVisibilityActionHint>,
    pub immich_visibility_view: crate::immich_visibility::ImmichVisibilityView,
    pub immich_locked_view: crate::immich_locked::ImmichLockedView,
    pub protected_view: crate::protection::ProtectedView,
    pub apple_visibility_hide_keys: Vec<crate::domain::AssetKey>,
    pub preview_choices: std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>>,
    pub remote_version: Option<crate::immich::Version>,
    pub editing_targets: std::collections::BTreeMap<String, Vec<crate::editing::EditingTarget>>,
    pub metadata_targets: std::collections::BTreeMap<String, Vec<crate::metadata::MetadataTarget>>,
    pub preview_sources: std::collections::BTreeMap<String, crate::domain::AssetKey>,
    pub media: std::collections::BTreeMap<String, crate::media::PlaybackKind>,
    pub albums: Vec<crate::albums::AlbumView>,
    pub organization: crate::organization::OrganizationView,
    pub gallery_destinations: Vec<crate::browser::GalleryDestination>,
    pub gallery_selection: crate::gallery_selection::GallerySelection,
    pub browser: crate::browser::BrowserView,
    pub state: crate::privacy::PublishedLibrary,
    pub photos: Vec<UnifiedPhoto>,
    pub apple_scan_preview: bool,
    pub busy: bool,
    pub status: String,
    pub error: Option<String>,
    pub server_version: Option<String>,
    pub can_transfer: bool,
    pub pending_apple_count: usize,
    pub move_blockers: std::collections::BTreeMap<String, Vec<String>>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "swift-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ShellView {
    pub browser: crate::browser::BrowserOptions,
    pub library_readiness: LibraryReadiness,
    pub content_change_independent_providers: Vec<crate::domain::Provider>,
    pub import_notices: Vec<crate::external_import::ImportNotice>,
    pub live_placement_cleanup: Option<crate::immich_live_writes::LivePlacementCleanup>,
    pub ordinary_live_progress:
        Option<crate::immich_live_writes::ordinary_runtime::OrdinaryLiveReadProgress>,
    pub live_keep_prompt: Option<crate::immich_live_writes::LiveKeepPrompt>,
    pub live_placement_prompt: Option<crate::immich_live_writes::LivePlacementPrompt>,
    pub immich_live_resources: Option<crate::immich_live_resources::ImmichLiveResourcesView>,
    pub immich_archive_view: crate::immich_archive::ImmichArchiveView,
    pub private_content_revision: String,
    pub immich_visibility_view: crate::immich_visibility::ImmichVisibilityView,
    pub immich_locked_view: crate::immich_locked::ImmichLockedView,
    pub protected_view: crate::protection::ProtectedView,
    pub remote_version: Option<crate::immich::Version>,
    pub apple_scan_preview: bool,
    pub busy: bool,
    pub status: String,
    pub error: Option<String>,
    pub server_version: Option<String>,
    pub can_transfer: bool,
    pub schema_version: u32,
    pub apple_scope: String,
    pub connection: Option<ConnectionSettings>,
    pub immich_connections: Vec<crate::connections::ImmichConnection>,
    pub amazon_connection: Option<crate::amazon::Connection>,
    pub amazon_connections: Vec<crate::amazon::Connection>,
    pub connection_names: Vec<crate::connections::ConnectionName>,
    pub edit_clipboard: Option<crate::editing::EditClipboard>,
}

impl Suwop {
    #[must_use]
    pub fn shell_view(model: &Model) -> ShellView {
        let roster = model.roster();
        let (status, error) = public_messages(model);
        let edit_clipboard = model
            .catalog
            .read(|tx| {
                Ok(tx
                    .kv::<crate::editing::EditClipboard>("edit.clipboard")?
                    .map(|r| r.value))
            })
            .ok()
            .flatten()
            .and_then(|mut clipboard| {
                if let Some(key) = &clipboard.source_key
                    && (model.protected(key) || model.protection.denied.contains(key))
                {
                    return None;
                }
                if clipboard.source_key.as_ref().is_none_or(|key| {
                    Self::ordinary_content_membership(model, std::slice::from_ref(key))
                        .is_none_or(|(keys, _)| keys.is_empty())
                }) {
                    clipboard.source_name = "非公開の写真".into();
                }
                Some(clipboard)
            });
        ShellView {
            browser: model.browser.clone(),
            schema_version: model.state.schema_version,
            edit_clipboard,
            private_content_revision: ordinary_revision(
                model.session.as_ref().map(|s| s.scope.as_str()),
                model
                    .ordinary_generation
                    .load(std::sync::atomic::Ordering::SeqCst),
            ),
            status,
            error,
            can_transfer: can_transfer(model),
            import_notices: crate::external_import::history::current_notices(model),
            apple_scope: roster.apple_scope,
            connection: roster.connection,
            immich_connections: roster.immich_connections,
            amazon_connection: roster.amazon_connection,
            amazon_connections: roster.amazon_connections,
            connection_names: roster.connection_names,
            library_readiness: library_readiness(model),
            content_change_independent_providers: vec![crate::domain::Provider::Immich],
            live_placement_cleanup: crate::immich_live_writes::runtime::cleanup(model),
            ordinary_live_progress: crate::immich_live_writes::ordinary_runtime::progress(model),
            live_keep_prompt: crate::immich_live_writes::runtime::recovery::prompt(model),
            live_placement_prompt: crate::immich_live_writes::runtime::prompt(model),
            immich_live_resources: crate::immich_live_resources::view(model),
            immich_archive_view: crate::immich_archive::view(model),
            immich_visibility_view: crate::immich_visibility::view(model),
            immich_locked_view: crate::immich_locked::view(model),
            protected_view: crate::protection::view(model),
            remote_version: model.session.as_ref().map(|s| s.version.clone()),
            apple_scan_preview: model.current_apple_scan_preview().is_some(),
            busy: model.busy,
            server_version: model.session.as_ref().map(|s| s.version.description()),
        }
    }
}
#[derive(Debug, Default)]
pub struct Suwop;
impl crux_core::App for Suwop {
    type Event = Event;
    type Model = Model;
    type ViewModel = ViewModel;
    type Effect = Effect;
    fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
        if model.access.uncertain() {
            model.set_persistence_uncertain(PersistenceUncertainty::Receipt, true);
        }

        let command = Self::reduce(event, model)
            .and(crate::immich_live_writes::ordinary_images::reconcile(model));
        model.state.amazon_uploads.clear();
        model.state.pending_uploads.clear();
        model.state.upload_intents.clear();
        crate::organization_people::reconcile(model);

        command
    }
    fn view(&self, model: &Model) -> ViewModel {
        Self::library_view(model)
    }
}
impl Suwop {
    fn reduce(event: Event, model: &mut Model) -> Command<Effect, Event> {
        if crate::gallery_selection::update(&event, model) {
            return Command::done();
        }
        if let Some(command) = crate::organization_people::update(&event, model) {
            return command;
        }
        if crate::workflow::metadata_event_blocked(&event, &model.catalog) {
            model.error = Some("この写真には結果不明の情報変更があります。変更履歴で保存先の状態を確認してください。".into());
            return Command::done();
        }
        if let Some(command) = crate::immich_live_writes::ordinary_images::update(&event, model) {
            return command;
        }
        if let Some(command) = crate::immich_live_writes::runtime::update(&event, model) {
            return command;
        }
        // Internal count-only notifications cannot change catalog or authority.
        if let Event::FetchProgress { status } = event {
            model.fetch_status = Some(status);
            return Command::done();
        }
        if let Event::RetryPrivateMediaCleanup {
            recovery_id,
            expected_attempt,
        } = &event
        {
            return crate::private_media_cleanup::retry(model, recovery_id, *expected_attempt);
        }
        let (event, cleanup) = match crate::private_media_capture::intercept(event, model) {
            Ok(result) => result,
            Err(command) => return *command,
        };
        // The original event is reduced synchronously. Only cleanup work is asynchronous;
        // an old cancellation/Finished event must never be re-enqueued behind new work.
        cleanup.and(Self::update_after_capture(event, model))
    }

    /// Ordinary membership has no clock-dependent grants. Native callers still
    /// validate their presentation context before and after every read.
    #[must_use]
    pub fn ordinary_content_membership(
        model: &Model,
        requested: &[crate::domain::AssetKey],
    ) -> Option<(Vec<crate::domain::AssetKey>, String)> {
        use std::sync::atomic::Ordering::SeqCst;
        let generation = model.ordinary_generation.load(SeqCst);
        let session = crate::session::SessionSnapshot::from_model(model);
        let keys = model
            .catalog
            .read(|tx| {
                let mut allowed = Vec::new();
                for key in requested {
                    if session.ready
                        && session.roster.iter().any(|(provider, scope, access)| {
                            *provider == key.provider
                                && *scope == key.scope
                                && *access != ScanAccess::Unavailable
                        })
                        && tx.visible_id(key, session.apple_ok)?.is_some()
                        && tx.asset(key)?.is_some_and(|asset| asset.content_visible())
                    {
                        allowed.push(key.clone());
                    }
                }
                Ok(allowed)
            })
            .ok()?;
        (model.ordinary_generation.load(SeqCst) == generation).then(|| {
            (
                keys,
                ordinary_revision(model.session.as_ref().map(|s| s.scope.as_str()), generation),
            )
        })
    }

    fn update_after_capture(event: Event, model: &mut Model) -> Command<Effect, Event> {
        if let Some(command) = crate::immich_live_writes::ordinary_runtime::update(&event, model) {
            return command;
        }
        if let Some(command) = crate::immich_live_resources::update(&event, model) {
            return command;
        }
        let (advance_generation, connection_changed) = match event.policy().ordinary_generation {
            OrdinaryGeneration::Keep => (false, false),
            OrdinaryGeneration::Advance => (true, false),
            OrdinaryGeneration::ConnectionChange => (true, true),
            OrdinaryGeneration::CompareProgress => (
                model.catalog.read(crate::journal_store::live_revision).ok()
                    != Some(model.security_revision),
                false,
            ),
            OrdinaryGeneration::Finished(session) => (
                true,
                model.session.as_ref().map(|s| &s.scope) != session.map(|s| &s.scope),
            ),
        };
        if advance_generation {
            model
                .ordinary_generation
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if connection_changed {
                model.immich_archive.scene_id = None;
            }
            crate::immich_archive::invalidate(model);
        }
        let selected_cleanup = crate::ordinary_selected::reconcile(&event, model);
        if let Some(command) = crate::staged_image::update(&event, model)
            .or_else(|| crate::ordinary_selected::update(&event, model))
        {
            return selected_cleanup
                .and(command)
                .and(crate::ordinary_selected::reconcile_current(model))
                .and(crate::immich_locked::video::reconcile(model))
                .and(crate::immich_locked::live::reconcile(model));
        }
        if let Event::OrdinarySelectedRefreshFinished {
            result,
            expected_generation,
            refresh_id,
            origin,
        } = event.clone()
        {
            return selected_cleanup
                .and(crate::ordinary_selected::finish_refresh(
                    model,
                    result,
                    expected_generation,
                    refresh_id,
                    &origin,
                ))
                .and(crate::immich_locked::video::reconcile(model))
                .and(crate::immich_locked::live::reconcile(model));
        }
        if let Some(command) = crate::immich_archive::update(event.clone(), model) {
            return selected_cleanup
                .and(command)
                .and(crate::ordinary_selected::reconcile_current(model))
                .and(crate::immich_locked::video::reconcile(model))
                .and(crate::immich_locked::live::reconcile(model));
        }
        if let Some(command) = crate::immich_visibility::update(event.clone(), model) {
            return selected_cleanup
                .and(command)
                .and(crate::ordinary_selected::reconcile_current(model))
                .and(crate::immich_locked::video::reconcile(model))
                .and(crate::immich_locked::live::reconcile(model));
        }
        if let Some(command) = crate::immich_locked::update(event.clone(), model) {
            return selected_cleanup
                .and(command)
                .and(crate::ordinary_selected::reconcile_current(model))
                .and(crate::immich_locked::video::reconcile(model))
                .and(crate::immich_locked::live::reconcile(model));
        }
        let cleanup = if crate::immich_locked::invalidates(&event) {
            crate::immich_locked::close(model)
        } else {
            Command::done()
        };
        let library = Self::update_library(event, model);
        selected_cleanup
            .and(cleanup)
            .and(library)
            .and(crate::ordinary_selected::reconcile_current(model))
            .and(crate::immich_locked::video::reconcile(model))
            .and(crate::immich_locked::live::reconcile(model))
    }
    fn install_projection(model: &mut Model, mut state: SavedLibrary) {
        if crate::journal_store::Revisions::default()
            .project(&model.catalog, &mut state)
            .is_err()
        {
            model.access.mark_uncertain();
            state.snapshots.clear();
        }
        model.state = state;
    }
    fn update_library(event: Event, model: &mut Model) -> Command<Effect, Event> {
        let admission = event.policy().ordinary_admission;
        if admission == OrdinaryAdmission::RequiresConfirmedVisibilityBeforeProtection
            && model.write_gate().blocks(Gate::BeforeProtectionMutation)
        {
            model.error = Some("非表示変更の保存状態を先に確認してください。".into());
            return Command::done();
        }
        if let Some(command) = crate::protection::update(event.clone(), model) {
            return command;
        }
        if model.write_gate().blocks(Gate::library_workflow(admission)) {
            model.error = Some(LIBRARY_UNCERTAIN.into());
            return Command::done();
        }
        match event {
            Event::ChoosePreview { anchor, key } if !model.busy => {
                model.error = choose_preview(model, &anchor, &key).err();
                Command::done()
            }
            Event::BrowseAlbumCandidates { key } => {
                model.album_candidate_key = key;
                Command::done()
            }
            Event::EndOrganizationBrowse => {
                model.organization_reference = None;
                model.organization_error = None;
                Command::done()
            }
            Event::BrowseOrganization { reference } => {
                model.organization_error = reference.validate().err();
                model.organization_reference =
                    model.organization_error.is_none().then_some(reference);
                Command::done()
            }
            Event::Browse { options } => {
                model.browser = options;
                Command::done()
            }
            Event::FetchProgress { status } => {
                model.fetch_status = Some(status);
                Command::done()
            }
            Event::AppleScanPreview { preview } => {
                model.apple_scan_preview = preview.filter(|p| p.snapshot.assets.len() <= 32);
                Command::done()
            }
            Event::Progress {
                mut state,
                session,
                status,
                clear_count_progress,
            } => {
                if model.changed_during_work {
                    invalidate_apple(&mut state);
                }
                Self::install_projection(model, state);
                if let Some(session) = session {
                    model.session = Some(session);
                }
                model.status = status;
                let _ = model.fetch_status.take_if(|_| clear_count_progress);
                crate::protection::reconcile(model)
            }
            Event::Finished {
                mut state,
                session,
                status,
                error,
                preview_to_select,
            } => {
                if model.changed_during_work {
                    invalidate_apple(&mut state);
                }

                model.ready =
                    state.schema_version == crate::immich_live_writes::CURRENT_SCHEMA_VERSION;
                Self::install_projection(model, state);
                model.session = session;
                model.status = status;
                model.error = error;
                model.busy = false;
                model.apple_scan_preview = None;
                model.fetch_status = None;

                update_preview_preferences(model, preview_to_select);
                crate::protection::reconcile(model)
            }
            Event::AppleChanged => {
                model
                    .apple_generation
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if let Err(error) = model.access.revoke(&model.catalog, Some(Provider::Apple)) {
                    model.error = Some(error);
                }
                invalidate_apple(&mut model.state);
                model.apple_scan_preview = None;
                model.changed_during_work = model.busy;
                crate::protection::reconcile(model)
            }
            _ if model.busy => Command::done(),
            event => Self::start_workflow(event, model),
        }
    }
    fn start_workflow(event: Event, model: &mut Model) -> Command<Effect, Event> {
        model.security_revision = model
            .catalog
            .read(crate::journal_store::live_revision)
            .unwrap_or(-1);
        model.busy = true;
        model.apple_scan_preview = None;
        model.error = None;
        model.changed_during_work = false;
        model.status = crate::workflow::initial_status(&event).into();
        let origin = crate::ordinary_selected::RefreshOrigin::capture(model);
        let library = crate::workflow::Library {
            catalog: model.catalog.clone(),
            access: model.access.clone(),
            state: SavedLibrary {
                schema_version: if model.ready {
                    crate::immich_live_writes::CURRENT_SCHEMA_VERSION
                } else {
                    0
                },
                receipts: model.state.receipts.clone(),
                snapshots: model.state.snapshots.clone(),
                albums: model.state.albums.clone(),
                trash: model.state.trash.clone(),
                ..SavedLibrary::default()
            },
            session: model.session.clone(),
        };
        let apple_generation = model.apple_generation.clone();
        let denied_content = std::collections::BTreeSet::new();
        let ordinary_generation = model.ordinary_generation.clone();
        let expected_generation = ordinary_generation.load(std::sync::atomic::Ordering::SeqCst);
        let is_refresh = matches!(event, Event::Refresh { .. });
        let refresh_id = if is_refresh {
            model.ordinary_selected.refresh_sequence =
                model.ordinary_selected.refresh_sequence.wrapping_add(1);
            let id = model.ordinary_selected.refresh_sequence;
            model.ordinary_selected.active_refresh = Some(id);
            id
        } else {
            model.ordinary_selected.active_refresh = None;
            0
        };
        Command::new(move |ctx| async move {
            let result = crate::workflow::run_in_library(
                &ctx,
                event,
                library,
                apple_generation,
                denied_content,
                ordinary_generation,
            )
            .await;
            if is_refresh {
                ctx.send_event(Event::OrdinarySelectedRefreshFinished {
                    result: Box::new(result),
                    expected_generation,
                    refresh_id,
                    origin,
                });
                return;
            }
            ctx.send_event(Event::Finished {
                state: result.state,
                session: result.session,
                status: result.status,
                error: result.error,
                preview_to_select: result.preview_to_select,
            });
        })
    }
    fn transfer_queries(
        model: &Model,
    ) -> (
        std::collections::BTreeMap<String, Vec<String>>,
        Vec<crate::transfer_presentation::TransferTarget>,
    ) {
        let session = crate::session::SessionSnapshot::from_model(model);
        model
            .catalog
            .read(|tx| {
                let receipts = crate::query::Receipts {
                    after: None,
                    limit: 100,
                }
                .read(tx, &session, 0)?;
                let targets = crate::query::TransferTargets {}.read(tx, &session, 0)?;
                Ok((
                    receipts
                        .into_iter()
                        .filter(|r| {
                            tx.receipt(&r.id).is_ok_and(|row| {
                                row.is_some_and(|row| {
                                    let keys = row
                                        .value
                                        .source
                                        .iter()
                                        .chain(&row.value.destination)
                                        .map(|a| a.key.clone())
                                        .collect::<Vec<_>>();
                                    tx.fences(&keys).is_ok_and(|f| {
                                        !f.iter().any(|(_, kind)| {
                                            use suwop_catalog::fences::FenceKind;
                                            matches!(
                                                kind,
                                                FenceKind::AppProtected
                                                    | FenceKind::LiveHeld
                                                    | FenceKind::ImmichVisibility
                                            )
                                        })
                                    })
                                })
                            })
                        })
                        .map(|r| (r.id, r.move_blockers))
                        .collect(),
                    targets,
                ))
            })
            .unwrap_or_default()
    }
    fn library_view(model: &Model) -> ViewModel {
        let can_transfer = can_transfer(model);
        let ordinary = crate::journal_store::published(model);
        let (move_blockers, transfer_targets) = Self::transfer_queries(model);
        let operation_public = crate::privacy::PublishedLibrary::from_canonical(&ordinary);
        let public = paired_public_library(model, &ordinary, &operation_public);
        let photos = crate::display_catalog::photos(&public.snapshots, &public.receipts);
        let preview_choices = photo_preview_choices(model, &public, &photos);
        let displayed_dates = displayed_dates(&preview_choices);
        let (ordinary_content_keys, private_content_revision) =
            ordinary_projection(model, &operation_public);
        let descriptions = public_descriptions(model, &photos, &ordinary_content_keys);
        let (status, error) = public_messages(model);
        let metadata_operations = public_metadata(model, &ordinary_content_keys);
        let gallery_destinations = crate::browser::gallery_destinations(&public);
        let move_sources = crate::transfer_presentation::move_sources(&public, &photos);
        ViewModel {
            library_readiness: library_readiness(model),
            content_change_independent_providers: vec![crate::domain::Provider::Immich],
            transfer_targets,
            move_sources,
            apple_scan_preview: model.current_apple_scan_preview().is_some(),
            import_notices: crate::external_import::history::notices(model, &ordinary_content_keys),
            external_imports: public_imports(model, &ordinary_content_keys),
            metadata_restore_availability: public_metadata_restore(model, &metadata_operations),
            metadata_operations,
            live_placement_cleanup: crate::immich_live_writes::runtime::cleanup(model),
            ordinary_live_image_pending: crate::immich_live_writes::ordinary_images::pending(model),
            ordinary_live_images: crate::immich_live_writes::ordinary_images::images(model),
            ordinary_live_progress: crate::immich_live_writes::ordinary_runtime::progress(model),
            live_placement_candidates: crate::immich_live_writes::runtime::history::candidates(
                model,
                &operation_public,
            ),
            ordinary_live_actions: crate::immich_live_writes::ordinary_runtime::actions(model),
            live_placement_history: crate::immich_live_writes::runtime::history::view(model),
            live_keep_prompt: crate::immich_live_writes::runtime::recovery::prompt(model),
            ordinary_live_pairs: crate::immich_live_writes::ordinary_runtime::presentations(model),
            live_placement_prompt: crate::immich_live_writes::runtime::prompt(model),
            private_media_cleanup: crate::private_media_cleanup::projection(model),
            ordinary_selected_presentation: crate::ordinary_selected::presentations(model),
            ordinary_selected_images: crate::ordinary_selected::images(model),
            ordinary_selected_pending: crate::ordinary_selected::pending(model),
            ordinary_selected_generation: crate::ordinary_selected::generation(model),
            organization: organization_view(model, &operation_public, &ordinary_content_keys),
            gallery_destinations,
            gallery_selection: crate::gallery_selection::reconcile(
                &photos,
                &ordinary_content_keys,
                &crate::gallery_selection::projected_keys(model),
            ),
            ordinary_content_keys,
            private_content_revision,
            immich_archive_view: crate::immich_archive::view(model),
            immich_archive_actions: crate::immich_archive::actions_for_public(
                model,
                &ordinary,
                &operation_public,
            ),
            immich_visibility_actions: crate::immich_visibility::actions_for_public(
                model,
                &ordinary,
                &operation_public,
            ),
            immich_visibility_view: crate::immich_visibility::view(model),
            immich_live_resources: crate::immich_live_resources::view(model),
            immich_locked_view: crate::immich_locked::view(model),
            protected_view: crate::protection::view(model),
            apple_visibility_hide_keys: apple_visibility_hide_keys(model, &ordinary),
            remote_version: model.session.as_ref().map(|s| s.version.clone()),
            editing_targets: public_editing_targets(model, &photos, &operation_public),
            metadata_targets: public_metadata_targets(model, &photos, &operation_public),
            preview_sources: public_preview_sources(&preview_choices),
            preview_choices,
            media: public_media(&photos),
            albums: crate::albums::views_for_picker(
                &public.albums,
                &photos,
                &public.snapshots,
                model.album_candidate_key.as_ref(),
            ),
            browser: crate::browser::browse_with_descriptions(
                &photos,
                &model.browser,
                &displayed_dates,
                &descriptions,
            ),
            photos,
            pending_apple_count: pending_apple_count(&public),
            state: with_apple_visibility_availability(model, public),
            busy: model.busy,
            status,
            error,
            server_version: model.session.as_ref().map(|s| s.version.description()),
            can_transfer,
            move_blockers,
        }
    }
}
fn library_readiness(model: &Model) -> LibraryReadiness {
    if model.ready {
        LibraryReadiness::Ready
    } else {
        LibraryReadiness::NotReady
    }
}

fn with_apple_visibility_availability(
    model: &Model,
    mut public: crate::privacy::PublishedLibrary,
) -> crate::privacy::PublishedLibrary {
    if model.write_gate().blocks(Gate::LibraryWorkflow) {
        for record in &mut public.apple_visibility_operations {
            record.can_inspect = false;
            record.can_unhide = false;
        }
    }
    public
}

fn public_metadata_restore(
    model: &Model,
    records: &[crate::metadata::MetadataRecord],
) -> Vec<crate::metadata::MetadataRestoreAvailability> {
    if model.write_gate().blocks(Gate::LibraryWorkflow) {
        vec![]
    } else {
        crate::metadata::restore_availability(records)
    }
}

fn public_metadata_targets(
    model: &Model,
    photos: &[UnifiedPhoto],
    public: &crate::privacy::PublishedLibrary,
) -> std::collections::BTreeMap<String, Vec<crate::metadata::MetadataTarget>> {
    let access = crate::metadata::MetadataAccess::new(&public.snapshots);
    let blocked = model.write_gate().blocks(Gate::LibraryWorkflow);
    photos
        .iter()
        .map(|photo| {
            let mut targets = access.targets(photo);
            if blocked {
                for target in &mut targets {
                    target.can_remove_location = false;
                    target
                        .disabled_reason
                        .get_or_insert_with(|| LIBRARY_UNCERTAIN.into());
                }
            }
            (crate::browser::photo_id(photo), targets)
        })
        .collect()
}

fn public_preview_sources(
    choices: &std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>>,
) -> std::collections::BTreeMap<String, crate::domain::AssetKey> {
    choices
        .iter()
        .filter_map(|(id, choices)| {
            crate::media::selected_preview(choices).map(|key| (id.clone(), key))
        })
        .collect()
}

fn public_editing_targets(
    model: &Model,
    photos: &[UnifiedPhoto],
    public: &crate::privacy::PublishedLibrary,
) -> std::collections::BTreeMap<String, Vec<crate::editing::EditingTarget>> {
    let access = crate::editing::EditingAccess::new(&public.snapshots, &model.roster().apple_scope);
    let blocked = model.write_gate().blocks(Gate::LibraryWorkflow);
    photos
        .iter()
        .map(|photo| {
            let mut targets = access.targets(photo);
            if blocked {
                for target in &mut targets {
                    target
                        .disabled_reason
                        .get_or_insert_with(|| LIBRARY_UNCERTAIN.into());
                }
            }
            (crate::browser::photo_id(photo), targets)
        })
        .collect()
}

fn organization_view(
    model: &Model,
    public: &crate::privacy::PublishedLibrary,
    keys: &[crate::domain::AssetKey],
) -> crate::organization::OrganizationView {
    let mut view = if model.organization_reference.is_some() {
        crate::organization::project(
            &public.snapshots,
            keys,
            model.organization_reference.as_ref(),
            model.organization_error.as_ref(),
        )
    } else {
        crate::organization::OrganizationView {
            error: model.organization_error.clone(),
            ..crate::organization::OrganizationView::default()
        }
    };
    view.people = crate::organization_people::view(model);
    view
}

fn pending_apple_count(public: &crate::privacy::PublishedLibrary) -> usize {
    public
        .snapshots
        .iter()
        .filter(|s| matches!(s.provider, Provider::Apple | Provider::Amazon))
        .flat_map(|s| &s.assets)
        .filter(|a| !a.fingerprints_complete())
        .count()
}
fn public_messages(model: &Model) -> (String, Option<String>) {
    (
        model
            .fetch_status
            .clone()
            .unwrap_or_else(|| model.status.clone()),
        model.error.clone(),
    )
}
fn apple_visibility_hide_keys(
    model: &Model,
    ordinary: &SavedLibrary,
) -> Vec<crate::domain::AssetKey> {
    if model.ready && !model.busy && !model.write_gate().blocks(Gate::LibraryWorkflow) {
        crate::apple_visibility::hide_keys(ordinary)
    } else {
        vec![]
    }
}
fn displayed_dates(
    previews: &std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>>,
) -> std::collections::BTreeMap<String, Option<f64>> {
    previews
        .iter()
        .map(|(id, choices)| {
            (
                id.clone(),
                choices
                    .iter()
                    .find(|c| c.selected)
                    .and_then(|c| c.captured_at),
            )
        })
        .collect()
}
fn choose_preview(
    model: &mut Model,
    anchor: &crate::domain::AssetKey,
    key: &crate::domain::AssetKey,
) -> Result<(), String> {
    if !model.ready {
        return Err("写真ライブラリを読み込んでください。".into());
    }
    if model.protection.denied.contains(anchor) || model.protection.denied.contains(key) {
        return Err("保護した写真を通常の一覧から表示できません。".into());
    }
    if anchor == key
        && crate::immich_live_writes::ordinary_runtime::image_proof(model, anchor).is_some()
    {
        return Ok(());
    }
    let ok = crate::session::SessionSnapshot::from_model(model).apple_ok;
    let enabled = |k: &crate::domain::AssetKey| {
        model.access.access(k.provider, &k.scope) != ScanAccess::Unavailable
    };
    if !enabled(anchor) || !enabled(key) {
        return Err("写真の可視性を確認してください。".into());
    }
    model
        .catalog
        .write(|tx| {
            let (id, pk) = tx
                .read()
                .visible_identity(key, ok)?
                .ok_or(suwop_catalog::StoreError::Stale)?;
            if tx.read().visible_id(anchor, ok)? != Some(id) {
                return Err(suwop_catalog::StoreError::Stale);
            }
            tx.prefer_preview(suwop_catalog::AssetPk(pk))
        })
        .map_err(|_| "この写真に属する表示元を選んでください。")?;
    Ok(())
}
fn update_preview_preferences(model: &mut Model, selected: Option<crate::domain::AssetKey>) {
    if let Some(key) = selected {
        let _ = choose_preview(model, &key, &key);
    }
}
pub(crate) fn invalidate_apple(state: &mut SavedLibrary) {
    for s in state
        .albums
        .iter_mut()
        .filter(|s| s.provider == Provider::Apple)
    {
        s.access = ScanAccess::Unavailable;
    }
    for s in state
        .snapshots
        .iter_mut()
        .filter(|s| s.provider == Provider::Apple)
    {
        s.access = ScanAccess::Unavailable;
    }
}

pub async fn io<T: serde::de::DeserializeOwned>(
    ctx: &Context,
    op: ShellOperation,
) -> Result<T, String> {
    io_with_failure(ctx, op).await.map_err(String::from)
}

pub(crate) async fn io_with_failure<T: serde::de::DeserializeOwned>(
    ctx: &Context,
    op: ShellOperation,
) -> Result<T, ShellFailure> {
    let response = ctx.request_from_shell(op).await;
    if let Some(error) = response.error {
        return Err(error);
    }
    serde_json::from_value(response.value.unwrap_or(Value::Null))
        .map_err(|_| ShellFailure::Failed("入出力の形式が不正です。".into()))
}

impl std::fmt::Debug for EffectFfi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EffectFfi::Io")
    }
}

pub(crate) fn ordinary_revision(scope: Option<&str>, generation: u64) -> String {
    use sha2::Digest;
    crate::domain::hex(&sha2::Sha256::digest(
        serde_json::to_vec(&(generation, scope)).unwrap_or_default(),
    ))
}

fn ordinary_projection(
    model: &Model,
    public: &crate::privacy::PublishedLibrary,
) -> (Vec<crate::domain::AssetKey>, String) {
    (
        ordinary_keys(public),
        ordinary_revision(
            model.session.as_ref().map(|s| s.scope.as_str()),
            model
                .ordinary_generation
                .load(std::sync::atomic::Ordering::SeqCst),
        ),
    )
}
fn ordinary_keys(public: &crate::privacy::PublishedLibrary) -> Vec<crate::domain::AssetKey> {
    let keys: Vec<_> = public
        .snapshots
        .iter()
        .filter(|snapshot| snapshot.access != crate::domain::ScanAccess::Unavailable)
        .flat_map(|snapshot| {
            snapshot
                .assets
                .iter()
                .filter(|asset| asset.content_visible())
                .map(|asset| asset.key.clone())
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();

    keys
}

fn can_transfer(model: &Model) -> bool {
    let roster = model.roster();
    model.ready
        && (model.session.is_some()
            || !roster.immich_connections.is_empty()
            || !roster.amazon_connections.is_empty()
            || roster.amazon_connection.is_some())
        && !model.busy
        && !model.write_gate().blocks(Gate::LibraryWorkflow)
}

fn paired_public_library(
    model: &Model,
    ordinary: &SavedLibrary,
    operation_public: &crate::privacy::PublishedLibrary,
) -> crate::privacy::PublishedLibrary {
    let mut public =
        crate::ordinary_selected::public_library_from(model, ordinary, operation_public.clone());
    // Fresh pair proofs extend display only. Operation permissions continue
    // to use canonical operation_public and its historical mutation fences.
    for asset in crate::immich_live_writes::ordinary_runtime::assets(model) {
        if let Some(snapshot) = public.snapshots.iter_mut().find(|snapshot| {
            snapshot.provider == asset.key.provider
                && snapshot.scope == asset.key.scope
                && snapshot.access == crate::domain::ScanAccess::Full
        }) {
            snapshot.assets.retain(|prior| prior.key != asset.key);
            snapshot.assets.push(asset);
        }
    }
    public
}

fn public_media(
    photos: &[UnifiedPhoto],
) -> std::collections::BTreeMap<String, crate::media::PlaybackKind> {
    photos
        .iter()
        .filter_map(|photo| {
            crate::media::kind(photo).map(|kind| (crate::browser::photo_id(photo), kind))
        })
        .collect()
}

fn preview_keys(
    tx: &suwop_catalog::ReadTx<'_>,
) -> Result<Vec<crate::domain::AssetKey>, suwop_catalog::StoreError> {
    tx.preview_keys()
}
fn photo_preview_choices(
    model: &Model,
    public: &crate::privacy::PublishedLibrary,
    photos: &[UnifiedPhoto],
) -> std::collections::BTreeMap<String, Vec<crate::media::PreviewChoice>> {
    let preview_access =
        crate::media::PreviewAccess::with_connections(public, model.session.as_ref());
    let preferences = model.catalog.read(preview_keys).unwrap_or_default();
    let choices: std::collections::BTreeMap<_, _> = photos
        .iter()
        .map(|p| {
            (
                crate::browser::photo_id(p),
                preview_access.choices(p, &preferences),
            )
        })
        .collect();
    choices
}

fn public_descriptions(
    model: &Model,
    photos: &[UnifiedPhoto],
    ordinary_content_keys: &[crate::domain::AssetKey],
) -> std::collections::BTreeMap<String, String> {
    let records = crate::journal_store::metadata(model);
    let ordinary_content_keys: std::collections::BTreeSet<_> =
        ordinary_content_keys.iter().collect();
    photos
        .iter()
        .map(|photo| {
            let text = photo
                .assets
                .iter()
                .filter(|asset| ordinary_content_keys.contains(&asset.key))
                .filter_map(|asset| crate::metadata::description_for(&asset.key, &records))
                .collect::<Vec<_>>()
                .join(" ");
            (crate::browser::photo_id(photo), text)
        })
        .collect()
}

fn public_imports(
    model: &Model,
    ordinary_content_keys: &[crate::domain::AssetKey],
) -> Vec<crate::external_import::ImportJournal> {
    crate::journal_store::imports(model)
        .iter()
        .filter(|record| {
            let scope_valid = match record.destination {
                Provider::Apple => record.destination_scope == model.roster().apple_scope,
                Provider::Immich => model
                    .session
                    .as_ref()
                    .is_some_and(|session| session.scope == record.destination_scope),
                Provider::Amazon => false,
            };
            scope_valid
                && record
                    .source_keys
                    .iter()
                    .chain(&record.destination_keys)
                    .all(|key| ordinary_content_keys.contains(key))
        })
        .cloned()
        .collect()
}

fn public_metadata(
    model: &Model,
    ordinary_content_keys: &[crate::domain::AssetKey],
) -> Vec<crate::metadata::MetadataRecord> {
    crate::journal_store::metadata(model)
        .iter()
        .filter(|record| {
            !record.keys.is_empty()
                && record
                    .keys
                    .iter()
                    .all(|key| ordinary_content_keys.contains(key))
        })
        .cloned()
        .collect()
}
