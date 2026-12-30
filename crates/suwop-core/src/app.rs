use crux_core::{Command, capability::Operation, command::CommandContext, macros::effect};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    domain::{Provider, ScanAccess, TransferIntent},
    immich::Session,
    transport::HttpRequest,
};

#[cfg(any(test, feature = "test-support"))]
use crate::domain::UnifiedPhoto;
#[cfg(any(test, feature = "test-support"))]
mod inspection;
#[cfg(any(test, feature = "test-support"))]
pub use inspection::{Inspection, TestApp, TestLibrary};
pub(crate) mod apple_hints;
pub(crate) mod auto_index;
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
#[cfg(any(test, feature = "test-support"))]
mod fixture;
#[cfg(any(test, feature = "test-support"))]
pub use fixture::CatalogFixture;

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
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleRawInspect { source: crate::domain::AssetKey },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    ShowRawDiagnosis {
        name: String,
        #[serde(rename = "rawBytes")]
        raw_bytes: u64,
        #[serde(rename = "jpegBytes")]
        jpeg_bytes: u64,
        albums: u64,
        destination: String,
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
    AppleChanges {
        scope: String,
        since: String,
        #[serde(rename = "maxChanges")]
        max_changes: u32,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleScanOpen {
        scope: String,
        permission: bool,
        limit: u32,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleScanNext {
        scope: String,
        scan: String,
        limit: u32,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = true)))]
    AppleScanClose { scope: String, scan: String },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleHint {
        key: crate::domain::AssetKey,
        revision: String,
        resource: String,
        bytes: u64,
        request: Box<HttpRequest>,
    },
    #[cfg_attr(feature = "swift-schema", schemars(extend("x-suwop-completes-after-cancellation" = false)))]
    AppleFingerprint {
        keys: Vec<crate::domain::AssetKey>,
        network: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<String>,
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
    SetAutoCopy {
        destination: crate::browser::GalleryDestinationKey,
        mode: crate::query::CopyMode,
    },
    InspectOriginals {
        keys: Vec<crate::domain::AssetKey>,
        destination: crate::browser::GalleryDestinationKey,
        id: String,
        revision: String,
    },
    RepairRawStack {
        keys: Vec<crate::domain::AssetKey>,
        destination: crate::browser::GalleryDestinationKey,
        id: String,
        revision: String,
        jpeg: crate::domain::AssetKey,
        raw: crate::domain::AssetKey,
    },
    DiagnoseAppleRaw {
        keys: Vec<crate::domain::AssetKey>,
        destination: crate::browser::GalleryDestinationKey,
        id: String,
    },
    VerifyOriginals {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
        workspace: String,
    },
    CopyOriginals {
        keys: Vec<crate::domain::AssetKey>,
        destination: crate::browser::GalleryDestinationKey,
        revision: String,
        originals: Vec<(crate::domain::ResourceRole, String, u64)>,
        id: String,
        now: f64,
    },
    CopyNext {
        keys: Vec<crate::domain::AssetKey>,
        destination: crate::browser::GalleryDestinationKey,
        #[serde(default)]
        repair: Option<crate::query::RawGap>,
        id: String,
        now: f64,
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
        confirmed: bool,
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
    /// Reads what the provider holds now, in full. A scan keeps only the start of a long text.
    ReadMetadata {
        keys: Vec<crate::domain::AssetKey>,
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
    TrashBoth {
        keys: Vec<crate::domain::AssetKey>,
        id: String,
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
    ChangeSelection {
        change: Box<crate::query::SelectionWrite>,
    },
    ApplySelection {
        action: crate::gallery_selection::SelectionCommand,
    },
    BrowseOrganizationPeople,
    #[serde(skip)]
    OrganizationPeopleFinished {
        request: u64,
        result: Result<crate::organization_people::ResultData, String>,
    },
    BrowseHistory {
        family: String,
        after: Option<i64>,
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
        /// Photos are grouped by the days of this zone. Absent keeps the last one.
        #[serde(default, rename = "timeZone")]
        time_zone: Option<String>,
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
    SharedIndex {
        rows: Vec<crate::query::shared_index::IndexTicket>,
        clear: bool,
    },
    AppleHints {
        scope: String,
    },
    #[serde(skip)]
    AppleHinted {
        result: Box<apple_hints::Completion>,
    },
    ScopedCloud {
        through: i64,
        session: String,
    },
    #[serde(skip)]
    ScopedCloudFinished {
        reply: Box<auto_index::scoped::Reply>,
    },
    AutoIndex {
        network: bool,
        now: f64,
    },
    #[serde(skip)]
    AutoIndexed {
        batch: auto_index::Batch,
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
    AppleAlbumsChanged,
    /// The shell observed another change with uninterrupted Full authorization.
    /// A grant transition or Limited membership change always uses `AppleChanged`.
    AppleHistoryChanged {
        #[serde(default)]
        now: f64,
    },
    #[serde(skip)]
    OriginalsExported,
    #[serde(skip)]
    AppleCheckCompleted {
        error: Option<String>,
    },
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
    AppleScanProgress {
        generations: Option<(u64, u64)>,
    },
    #[serde(skip)]
    Progress {
        session: Option<Session>,
        status: String,
        clear_count_progress: bool,
    },
    #[serde(skip)]
    Finished {
        ready: bool,
        session: Option<Session>,
        status: String,
        error: Option<String>,
        preview_to_select: Option<crate::domain::AssetKey>,
    },
}
#[derive(Debug, Default)]
pub struct AppleObservation {
    pub(crate) scan_generations: Option<(u64, u64)>,
    albums_pending: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum AppleContentUpdate {
    Trash,
    PreparingOriginals,
    Refresh(suwop_catalog::ChangeSeq),
    Favorite(suwop_catalog::ChangeSeq),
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
    pub apple_observation: AppleObservation,
    pub apple_update: Option<AppleContentUpdate>,
    pub security_revision: i64,
    pub ordinary_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub immich_locked: crate::immich_locked::ImmichLockedModel,
    pub protection: crate::protection::ProtectionModel,
    pub persistence_uncertainties: WriteGate,
    /// Observation-only token shared with in-flight workflows; never persisted.
    pub apple_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// A provisional native scan is only used by read projections.
    pub album_candidate_key: Option<crate::albums::AlbumKey>,
    pub organization_people: crate::organization_people::PeopleState,
    pub history_after: [Option<i64>; 3],
    pub organization_reference: Option<crate::organization::OrganizationDate>,
    pub organization_error: Option<String>,
    pub browser: crate::browser::BrowserOptions,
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
    fn full_apple_only(&self) -> bool {
        let access = crate::session::SessionSnapshot::from_model(self);
        self.session.is_none()
            && matches!(
                access.roster.as_slice(),
                [(Provider::Apple, _, ScanAccess::Full)]
            )
    }
    fn preserves_apple_content(&self, event: &Event) -> bool {
        use suwop_catalog::Changes;
        if self.changed_during_work || !self.full_apple_only() {
            return false;
        }
        match self.apple_update {
            Some(AppleContentUpdate::Refresh(seq)) => matches!(
                self.catalog.changes_since(seq), Changes::Since(_, rows)
                    if rows.iter().all(|r| r.existing_assets == suwop_catalog::ExistingAssets::Untouched)
            ),
            Some(AppleContentUpdate::Favorite(seq)) => {
                matches!(event, Event::Finished { error: None, .. })
                    && matches!(
                        self.catalog.changes_since(seq), Changes::Since(_, rows)
                            if !rows.is_empty() && rows.iter().all(|r| r.existing_assets == suwop_catalog::ExistingAssets::FavoriteOnly)
                    )
            }
            Some(AppleContentUpdate::Trash | AppleContentUpdate::PreparingOriginals) | None => {
                false
            }
        }
    }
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
            apple_observation: AppleObservation::default(),
            apple_update: None,
            security_revision: 0,
            ordinary_generation: std::sync::Arc::default(),
            immich_locked: crate::immich_locked::ImmichLockedModel::default(),
            protection: crate::protection::ProtectionModel::default(),
            persistence_uncertainties: WriteGate::default(),
            apple_generation: std::sync::Arc::default(),
            album_candidate_key: None,
            organization_people: crate::organization_people::PeopleState::default(),
            history_after: [None; 3],
            organization_reference: None,
            organization_error: None,
            browser: crate::browser::BrowserOptions::default(),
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

    pub(crate) fn apple_scan_active(&self) -> bool {
        use std::sync::atomic::Ordering;
        self.busy
            && !self.write_gate().blocks(Gate::AppleScanProgress)
            && self.apple_observation.scan_generations
                == Some((
                    self.apple_generation.load(Ordering::Relaxed),
                    self.ordinary_generation.load(Ordering::SeqCst),
                ))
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
pub struct ShellView {
    pub ordinary_live_image_pending:
        Vec<crate::immich_live_writes::ordinary_images::PairImagePending>,
    pub ordinary_live_images: Vec<crate::immich_live_writes::ordinary_images::PairImageAccess>,
    pub ordinary_live_actions:
        Vec<crate::immich_live_writes::ordinary_runtime::OrdinaryLivePairAction>,
    pub live_placement_history: crate::immich_live_writes::LivePlacementHistory,
    pub ordinary_live_pairs: Vec<crate::immich_live_writes::ordinary::PairPresentation>,
    pub private_media_cleanup: Vec<crate::private_media_cleanup::PrivateMediaCleanupView>,
    pub ordinary_selected_presentation: Vec<crate::ordinary_selected::OrdinarySelectedPresentation>,
    pub ordinary_selected_pending: Vec<crate::ordinary_selected::OrdinarySelectedImageRequest>,
    pub ordinary_selected_images: Vec<crate::ordinary_selected::OrdinarySelectedImageAccess>,
    pub ordinary_selected_generation: u64,
    pub organization_reference: Option<crate::organization::OrganizationDate>,
    pub people: crate::organization_people::OrganizationPeopleView,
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
    pub apple_scan_active: bool,
    pub busy: bool,
    pub status: String,
    pub error: Option<String>,
    pub server_version: Option<String>,
    pub can_transfer: bool,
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
            ordinary_live_image_pending: crate::immich_live_writes::ordinary_images::pending(model),
            ordinary_live_images: crate::immich_live_writes::ordinary_images::images(model),
            ordinary_live_actions: crate::immich_live_writes::ordinary_runtime::actions(model),
            live_placement_history: crate::immich_live_writes::runtime::history::view(model),
            ordinary_live_pairs: crate::immich_live_writes::ordinary_runtime::presentations(model),
            private_media_cleanup: crate::private_media_cleanup::projection(model),
            ordinary_selected_presentation: crate::ordinary_selected::presentations(model),
            ordinary_selected_pending: crate::ordinary_selected::pending(model),
            ordinary_selected_images: crate::ordinary_selected::images(model),
            ordinary_selected_generation: crate::ordinary_selected::generation(model),
            organization_reference: model.organization_reference.clone(),
            people: crate::organization_people::view(model),
            browser: model.browser.clone(),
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
            apple_scan_active: model.apple_scan_active(),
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
    type ViewModel = ShellView;
    type Effect = Effect;
    fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
        if model.access.uncertain() {
            model.set_persistence_uncertain(PersistenceUncertainty::Receipt, true);
        }

        let command = Self::reduce(event, model)
            .and(crate::immich_live_writes::ordinary_images::reconcile(model));
        crate::immich_live_writes::ordinary_runtime::reconcile_gallery(model);
        crate::organization_people::reconcile(model);

        if model.apple_observation.albums_pending
            && !model.busy
            && model.ready
            && !model.write_gate().blocks(Gate::LibraryWorkflow)
            && model.access.start_apple_check(None)
        {
            model.apple_observation.albums_pending = false;
            return command.and(Self::apple_read(model, Event::AppleAlbumsChanged));
        }
        command
    }
    fn view(&self, model: &Model) -> ShellView {
        Self::shell_view(model)
    }
}
impl Suwop {
    fn reduce(event: Event, model: &mut Model) -> Command<Effect, Event> {
        // A catalog observation is independent of private presentation state.
        match event {
            Event::SharedIndex { rows, clear } => {
                if let Some(scope) = auto_index::scope(model) {
                    if let Err(error) = model
                        .catalog
                        .write(|tx| crate::query::shared_index::accept(tx, &scope, &rows, clear))
                    {
                        model.error = Some(crate::journal_store::failure(&model.access, error));
                    }
                } else {
                    model.error = Some(
                        "索引を適用できません。フルアクセスと処理状況を確認してください。".into(),
                    );
                }
                return Command::done();
            }
            Event::AppleHints { scope } => return apple_hints::start(model, &scope),
            Event::AppleHinted { result } => return apple_hints::finish(model, *result),
            Event::ScopedCloud { through, session } => {
                return auto_index::scoped::start(model, through, &session);
            }
            Event::ScopedCloudFinished { reply } => {
                return auto_index::scoped::finish(model, &reply);
            }
            Event::AutoIndex { network, now } => return auto_index::start(model, network, now),
            Event::AutoIndexed { batch } => return auto_index::finish(model, batch),
            Event::AppleAlbumsChanged => {
                model.apple_observation.albums_pending = true;
                return Command::done();
            }
            Event::OriginalsExported => {
                if matches!(
                    model.apple_update,
                    Some(AppleContentUpdate::PreparingOriginals)
                ) {
                    model.apple_update = None;
                }
                return Command::done();
            }
            Event::AppleHistoryChanged { now } => return Self::observe_apple(model, now),
            Event::AppleCheckCompleted { error } => return Self::finish_check(model, error),
            _ => {}
        }
        let event = if let Event::ApplySelection { action } = event {
            let Ok(event) = action.resolve(model) else {
                model.error = Some("選択した写真を確認できません。一覧を更新してください。".into());
                return Command::done();
            };
            event
        } else {
            event
        };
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
                        && ((key.provider == Provider::Apple && model.apple_scan_active())
                            || session.roster.iter().any(|(provider, scope, access)| {
                                *provider == key.provider
                                    && *scope == key.scope
                                    && *access != ScanAccess::Unavailable
                            }))
                        && tx.visible_id(key, session.apple_ok)?.is_some()
                        && !tx
                            .fences(std::slice::from_ref(key))?
                            .iter()
                            .any(|(_, kind)| {
                                matches!(
                                    kind,
                                    suwop_catalog::fences::FenceKind::LiveHeld
                                        | suwop_catalog::fences::FenceKind::ImmichVisibility
                                )
                            })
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
                session.is_some() || !model.preserves_apple_content(&event),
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
            Event::BrowseHistory { family, after } => {
                match family.as_str() {
                    "visibility" => model.history_after[0] = after,
                    "archive" => model.history_after[1] = after,
                    "live" => model.history_after[2] = after,
                    _ => {}
                }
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
            Event::AppleScanProgress { generations } => {
                model.apple_observation.scan_generations = generations;
                Command::done()
            }
            Event::Progress {
                session,
                status,
                clear_count_progress,
            } => {
                if let Some(session) = session {
                    model.session = Some(session);
                }
                model.status = status;
                let _ = model.fetch_status.take_if(|_| clear_count_progress);
                crate::protection::reconcile(model)
            }
            Event::Finished {
                ready,
                session,
                status,
                error,
                preview_to_select,
            } => {
                model.apple_update = None;
                model.ready = ready;
                model.session = session;
                model.status = status;
                model.error = error;
                model.busy = false;
                model.apple_observation.scan_generations = None;
                model.fetch_status = None;

                update_preview_preferences(model, preview_to_select);
                crate::protection::reconcile(model)
            }
            Event::AppleChanged => Self::apple_changed(model),
            _ if model.busy => Command::done(),
            event => Self::start_workflow(event, model),
        }
    }
    fn finish_check(model: &mut Model, error: Option<String>) -> Command<Effect, Event> {
        if model.error.is_none() {
            model.error = error;
        }
        let next = match model.access.finish_apple_check() {
            Some(now) => Self::observe_apple(model, now),
            None => Command::done(),
        };
        crate::protection::reconcile(model).and(next)
    }
    fn observe_apple(model: &mut Model, now: f64) -> Command<Effect, Event> {
        if !model.ready || model.write_gate().blocks(Gate::LibraryWorkflow) {
            return Self::apple_changed(model);
        }
        if !model.access.start_apple_check(Some(now)) {
            return Command::done();
        }
        // Original downloads themselves can emit PHChange. Ordinary trash
        // checks every target again inside performChanges. A planned copy
        // re-arms the fence before a fresh PhotoKit observation and any write.
        // Real permission transitions always advance the epoch in apple_changed.
        if model.busy
            && model.ordinary_selected.active_refresh.is_none()
            && !matches!(
                model.apple_update,
                Some(AppleContentUpdate::Trash | AppleContentUpdate::PreparingOriginals)
            )
        {
            // Fence writes without withdrawing the verified read grant.
            model
                .apple_generation
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            model.changed_during_work = true;
        }
        Self::apple_read(model, Event::AppleHistoryChanged { now })
    }
    fn apple_read(model: &mut Model, event: Event) -> Command<Effect, Event> {
        let library = crate::workflow::Library {
            catalog: model.catalog.clone(),
            access: model.access.clone(),
            ready: true,
            session: None,
        };
        let generation = model.apple_generation.clone();
        // The observer never reads Immich content. An unrelated ordinary
        // workflow finishing cannot cancel this independent Apple check.
        let ordinary = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(
            model
                .ordinary_generation
                .load(std::sync::atomic::Ordering::SeqCst),
        ));
        Command::new(move |ctx| async move {
            let result = crate::workflow::run_in_library(
                &ctx,
                event,
                library,
                generation,
                std::collections::BTreeSet::new(),
                ordinary,
            )
            .await;
            ctx.send_event(Event::AppleCheckCompleted {
                error: result.error,
            });
        })
    }
    fn apple_changed(model: &mut Model) -> Command<Effect, Event> {
        model.access.retire_apple_notices();
        model.apple_observation.albums_pending = false;
        model
            .apple_generation
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        model.access.revoke_albums(Some(Provider::Apple), None);
        if let Err(error) = model.access.revoke(&model.catalog, Some(Provider::Apple)) {
            model.error = Some(error);
        }
        if model.apple_observation.scan_generations.take().is_some()
            && model
                .catalog
                .write(|tx| {
                    tx.hide_apple_preview()?;
                    Ok(())
                })
                .is_err()
        {
            model.access.mark_uncertain();
        }
        model.changed_during_work = model.busy;
        crate::protection::reconcile(model)
    }
    fn start_workflow(event: Event, model: &mut Model) -> Command<Effect, Event> {
        // Reject malformed user input before Finished invalidates the open editor.
        // The write path still validates the full target and each member.
        if let Event::EditMetadata { edit, .. } = &event
            && let Err(message) = edit.change()
        {
            model.error = Some(message);
            return Command::done();
        }
        model.apple_update = match &event {
            Event::InspectOriginals { .. }
            | Event::RepairRawStack { .. }
            | Event::CopyOriginals { .. } => Some(AppleContentUpdate::PreparingOriginals),
            Event::TrashBoth { .. } | Event::TrashApple { .. } => Some(AppleContentUpdate::Trash),
            Event::Refresh { .. } if model.full_apple_only() => {
                Some(AppleContentUpdate::Refresh(model.catalog.seq()))
            }
            Event::SetFavorite { .. } if model.full_apple_only() => {
                Some(AppleContentUpdate::Favorite(model.catalog.seq()))
            }
            _ => None,
        };
        model.security_revision = model
            .catalog
            .read(crate::journal_store::live_revision)
            .unwrap_or(-1);
        model.busy = true;
        model.apple_observation.scan_generations = None;
        model.error = None;
        model.changed_during_work = false;
        model.status = crate::workflow::initial_status(&event).into();
        let origin = crate::ordinary_selected::RefreshOrigin::capture(model);
        let library = crate::workflow::Library {
            catalog: model.catalog.clone(),
            access: model.access.clone(),
            ready: model.ready,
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
                ready: result.ready,
                session: result.session,
                status: result.status,
                error: result.error,
                preview_to_select: result.preview_to_select,
            });
        })
    }
}
fn library_readiness(model: &Model) -> LibraryReadiness {
    if model.ready {
        LibraryReadiness::Ready
    } else {
        LibraryReadiness::NotReady
    }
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
    let ok = crate::session::SessionSnapshot::from_model(model).apple_ok;
    let enabled = |k: &crate::domain::AssetKey| {
        model.access.access(k.provider, &k.scope) != ScanAccess::Unavailable
            || crate::immich_live_writes::ordinary_runtime::image_proof(model, k).is_some()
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
