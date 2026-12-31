use schemars::JsonSchema;
use std::io::Write;
use suwop_core::{
    app::{Event, ShellFailure, ShellOperation, ShellView},
    domain::{AppleFacts, AppleImportPlan, TransferBundle},
    immich::{HttpRequest, HttpResponse},
    workflow::HashResult,
};
#[derive(JsonSchema)]
#[allow(dead_code)]
struct Protocol {
    locked_page: suwop_core::immich_locked::LockedPage,
    anchor_reply: suwop_core::query::AnchorReply,
    viewer_anchor: suwop_core::query::ViewerAnchor,
    album_member_key: suwop_core::query::AlbumMemberKey,
    album_members: suwop_core::query::AlbumMembers,
    collection_row: suwop_core::query::CollectionRow,
    collection_page: suwop_core::query::CollectionPage,
    photo_detail: suwop_core::query::PhotoDetail,
    photo_info: suwop_core::query::PhotoInfo,
    viewer_page: suwop_core::query::ViewerPage,
    viewer_items: suwop_core::query::ViewerItems,
    albums: suwop_core::query::Albums,
    album_cursor: suwop_core::query::AlbumCursor,
    album_summary: suwop_core::query::AlbumSummary,
    semantic_hits: suwop_core::query::SemanticHits,
    semantic_hit: suwop_core::query::SemanticHit,
    search_outline: suwop_core::query::SearchOutline,
    search_outline_reply: suwop_core::query::SearchOutlineReply,
    selection_counts: suwop_core::query::SelectionCounts,
    receipts: suwop_core::query::Receipts,
    receipt_cursor: suwop_core::query::ReceiptCursor,
    receipt_summary: suwop_core::query::ReceiptSummary,
    receipt_detail: suwop_core::query::ReceiptDetail,
    receipt_info: suwop_core::query::ReceiptInfo,
    import_readback: suwop_core::query::ImportReadback,
    journal_page: suwop_core::query::JournalPage,
    apple_trash_operation: suwop_core::trash::AppleTrashOperation,
    section_hint: suwop_core::query::SectionHint,
    journal_window: suwop_core::query::JournalWindow,
    trash_window: suwop_core::query::TrashWindow,
    journal_entry: suwop_core::query::JournalEntry,
    trash_counts: suwop_core::query::TrashCounts,
    trash_page: suwop_core::query::TrashPage,
    trash_row: suwop_core::query::TrashRow,
    organization_places: suwop_core::query::OrganizationPlaces,
    organization_duplicates: suwop_core::query::OrganizationDuplicates,
    organization_recollections: suwop_core::query::OrganizationRecollections,
    organization_records: suwop_core::query::OrganizationRecords,
    record_group_summary: suwop_core::query::RecordGroupSummary,
    record_entry: suwop_core::query::RecordEntry,
    photo_map: suwop_core::query::PhotoMap,
    recent_days: suwop_core::query::RecentDays,
    trips: suwop_core::query::Trips,
    asset_tiles: suwop_core::query::AssetTiles,
    pinned_albums: suwop_core::query::PinnedAlbums,
    pinned_album: suwop_core::query::PinnedAlbum,
    asset_tile: suwop_core::query::AssetTile,
    people: suwop_core::query::People,
    person_summary: suwop_core::query::PersonSummary,
    asset_metadata_entry: suwop_core::metadata::AssetMetadataEntry,
    apple_description: suwop_core::domain::AppleDescription,
    media_kind_tally: suwop_core::query::MediaKindTally,
    media_kind_reply: suwop_core::query::MediaKindReply,
    collection_lookup: suwop_core::query::CollectionLookup,
    burst_lookup: suwop_core::query::BurstLookup,
    burst_reply: suwop_core::query::BurstReply,
    suggestion_search: suwop_core::query::SuggestionSearch,
    suggestion_reply: suwop_core::query::SuggestionReply,
    insight_kind: suwop_core::analysis::InsightKind,
    insight_result: suwop_core::analysis::InsightResult,
    insight_page: suwop_core::analysis::InsightPage,
    insight_receipt: suwop_core::analysis::InsightReceipt,
    insight_progress: suwop_core::analysis::InsightProgress,
    index_export: suwop_core::query::shared_index::IndexExport,
    index_page: suwop_core::query::shared_index::IndexPage,
    raw_gap_search: suwop_core::query::RawGapSearch,
    raw_gap_page: suwop_core::query::RawGapPage,
    library_info: suwop_core::query::LibraryInfo,
    scope_count: suwop_core::query::ScopeCount,
    asset_record: suwop_core::query::AssetRecord,
    asset_reply: suwop_core::query::AssetReply,

    gallery_layout: suwop_core::query::GalleryLayout,
    date_sections: suwop_core::query::DateSections,
    gallery_page: suwop_core::query::GalleryPage,
    photo_tiles: suwop_core::query::PhotoTiles,
    position_of: suwop_core::query::PositionOf,
    window_delta: suwop_core::query::WindowDelta,
    window_layout: suwop_core::query::WindowLayout,
    section_page: suwop_core::query::SectionPage,
    tile_page: suwop_core::query::TilePage,
    photo_position: suwop_core::query::PhotoPosition,
    window_delta_reply: suwop_core::query::WindowDeltaReply,

    shell_failure: ShellFailure,
    organization_date: suwop_core::organization::OrganizationDate,
    current_movie_output: suwop_core::sharing::CurrentMovieOutput,
    current_media_export: suwop_core::sharing::CurrentMediaExport,
    import_item: suwop_core::external_import::ImportItem,
    collection_edit: suwop_core::albums::CollectionEdit,
    collection_snapshot: suwop_core::albums::AlbumSnapshot,
    metadata_edit: suwop_core::metadata::MetadataEdit,

    staged_image_ticket: suwop_core::staged_image::StagedImageTicket,
    staged_image_authority_kind: suwop_core::staged_image::StagedImageAuthorityKind,
    staged_image_release_scope: suwop_core::staged_image::StagedImageReleaseScope,
    staged_image_result: suwop_core::staged_image::StagedImageResult,
    scene_subsystem: suwop_core::app::SceneSubsystem,
    pair_image_ticket: suwop_core::immich_live_writes::PairImageTicket,
    pair_image_result: suwop_core::immich_live_writes::PairImageResult,
    live_resource_destination: suwop_core::immich_live_writes::LiveResourceDestination,
    live_keep_prompt: suwop_core::immich_live_writes::LiveKeepPrompt,
    pair_presentation: suwop_core::immich_live_writes::PairPresentation,
    live_placement_prompt: suwop_core::immich_live_writes::LivePlacementPrompt,
    live_placement_destination: suwop_core::immich_live_writes::LivePlacementDestination,
    amazon_request: suwop_core::amazon::Request,
    amazon_response: suwop_core::amazon::Response,
    amazon_upload_submission: suwop_core::amazon::UploadSubmission,
    amazon_hash: suwop_core::amazon::Hash,
    locked_media_inspection: suwop_core::immich_locked::media::LockedMediaInspection,
    locked_media_ticket: suwop_core::immich_locked::media::LockedMediaTicket,
    locked_media_pending: suwop_core::immich_locked::media::LockedMediaPending,
    locked_media_quiescence: suwop_core::immich_locked::media::LockedMediaQuiescence,
    locked_media_kind: suwop_core::immich_locked::media::LockedMediaKind,
    immich_locked_live_storage_facts: suwop_core::immich_locked::live::ImmichLockedLiveStorageFacts,
    immich_locked_live_read: suwop_core::immich_locked::live::ImmichLockedLiveRead,
    immich_locked_live_original: suwop_core::immich_locked::live::ImmichLockedLiveOriginal,
    immich_locked_live_prepared: suwop_core::immich_locked::live::ImmichLockedLivePrepared,
    immich_locked_live_renewed: suwop_core::immich_locked::live::ImmichLockedLiveRenewed,
    immich_locked_live_released: suwop_core::immich_locked::live::ImmichLockedLiveReleased,
    immich_locked_video_acquisition_renewed:
        suwop_core::immich_locked::video::ImmichLockedVideoAcquisitionRenewed,
    immich_locked_video_ticket: suwop_core::immich_locked::video::ImmichLockedVideoTicket,
    immich_locked_video_result: suwop_core::immich_locked::video::ImmichLockedVideoResult,
    immich_locked_video_prepared: suwop_core::immich_locked::video::ImmichLockedVideoPrepared,
    immich_locked_video_storage_facts:
        suwop_core::immich_locked::video::ImmichLockedVideoStorageFacts,
    inference_selection: suwop_core::inference::InferenceSelection,
    inference_status: suwop_core::inference::InferenceStatus,
    inference_spec: suwop_core::inference::InferenceSpec,
    analysis_model: suwop_core::analysis::AnalysisModel,
    analysis_budget: suwop_core::analysis::AnalysisBudget,
    embedding_input: suwop_core::analysis::EmbeddingInput,
    embedding_job: suwop_core::analysis::EmbeddingJob,
    analysis_status: suwop_core::analysis::AnalysisStatus,
    similarity_hit: suwop_core::analysis::SimilarityHit,
    immich_archive_prompt: suwop_core::immich_archive::ImmichArchivePrompt,
    immich_visibility_prompt: suwop_core::immich_visibility::ImmichVisibilityPrompt,
    protected_scene_phase: suwop_core::protection::ProtectionScenePhase,
    protected_auth_result: suwop_core::protection::ProtectedAuthResult,
    protected_challenge: suwop_core::protection::ProtectedChallenge,

    apple_visibility_inspection: suwop_core::apple_visibility::AppleVisibilityInspection,
    apple_visibility_apply: suwop_core::apple_visibility::AppleVisibilityApply,
    apple_visibility_prompt: suwop_core::apple_visibility::AppleVisibilityPrompt,
    apple_visibility_result: suwop_core::apple_visibility::AppleVisibilityResult,
    view: ShellView,
    snapshot: suwop_core::domain::LibrarySnapshot,
    photo: suwop_core::domain::UnifiedPhoto,
    transfer_target: suwop_core::query::TransferTarget,
    apple: AppleFacts,
    import: AppleImportPlan,
    bundle: TransferBundle,
    http: HttpRequest,
    response: HttpResponse,
    hash: HashResult,
    browser: suwop_core::browser::BrowserOptions,
    album_edit: suwop_core::albums::AlbumEdit,
    share_file: suwop_core::sharing::ShareFile,
    share_presentation: suwop_core::sharing::SharePresentation,
    playback: suwop_core::media::PlaybackPlan,
    apple_favorite_witness: suwop_core::apple_write::AppleFavoriteWitness,
    album_membership_expectation: suwop_core::albums::AlbumMembershipExpectation,
    apple_album_member_observation: suwop_core::apple_write::AppleAlbumMemberObservation,
    metadata_change: suwop_core::metadata::MetadataChange,
    apple_metadata_member: suwop_core::metadata::AppleMetadataMember,
    edit_draft_request: suwop_core::editing::EditDraftRequest,
    image_edit_state: suwop_core::editing::ImageEditState,
    editing_source_check: suwop_core::editing::EditingSourceCheck,
    apple_edit_input: suwop_core::editing::AppleEditInput,
    apple_edit_result: suwop_core::editing::AppleEditResult,
    image_edit_presentation: suwop_core::editing::ImageEditPresentation,
    image_render_plan: suwop_core::editing::ImageRenderPlan,
    native_color_plan: suwop_core::editing::NativeColorPlan,
    paste_edits_prompt: suwop_core::editing::PasteEditsPrompt,
    upload_resume_prompt: suwop_core::immich::UploadResumePrompt,
    upload_forget_prompt: suwop_core::immich::UploadForgetPrompt,
    upload_intent_forget_prompt: suwop_core::immich::UploadIntentForgetPrompt,

    apple_reversion_facts: suwop_core::editing::AppleReversionFacts,
    apple_reversion_result: suwop_core::editing::AppleReversionResult,
    reversion_prompt: suwop_core::editing::ReversionPrompt,
    apple_trash_prompt: suwop_core::trash::AppleTrashPrompt,
    apple_trash_inspection: suwop_core::trash::AppleTrashInspection,
    apple_trash_result: suwop_core::trash::AppleTrashResult,
    trash_prompt: suwop_core::trash::TrashPrompt,
    current_image_export: suwop_core::sharing::CurrentImageExport,
    current_image_facts: suwop_core::sharing::CurrentImageFacts,
    current_image_render_plan: suwop_core::sharing::CurrentImageRenderPlan,
    current_image_render_result: suwop_core::sharing::CurrentImageRenderResult,
}
fn shell_operation_tags() -> Result<(Vec<String>, Vec<String>), &'static str> {
    let operations = schemars::schema_for!(ShellOperation);
    let variants = operations.as_value()["oneOf"]
        .as_array()
        .ok_or("Expected a tagged shell operation schema")?;
    let mut kinds = Vec::with_capacity(variants.len());
    let mut completion_effects = Vec::new();
    for variant in variants {
        let tag = variant["properties"]["type"]["const"]
            .as_str()
            .ok_or("Missing shell operation tag")?;
        kinds.push(tag.to_owned());
        if variant["x-suwop-completes-after-cancellation"]
            .as_bool()
            .ok_or("Missing shell operation cancellation policy")?
        {
            completion_effects.push(tag.to_owned());
        }
    }
    Ok((kinds, completion_effects))
}

fn session_drain_policy() -> Result<std::collections::BTreeMap<String, &'static str>, &'static str>
{
    let events = schemars::schema_for!(Event);
    let variants = events.as_value()["oneOf"]
        .as_array()
        .ok_or("Expected a tagged event schema")?;
    variants
        .iter()
        .filter_map(|variant| {
            variant
                .get("x-suwop-session-drain")
                .map(|policy| (variant, policy))
        })
        .map(|(variant, policy)| {
            let tag = variant["properties"]["type"]["const"]
                .as_str()
                .ok_or("Missing session command tag")?;
            let policy = match policy.as_str() {
                Some("independent") => "independent",
                Some("independentWithMedia") => "independentWithMedia",
                _ => return Err("Unknown session command drain policy"),
            };
            Ok((tag.to_owned(), policy))
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut schema = schemars::schema_for!(Protocol);
    let (kinds, completion_effects) = shell_operation_tags()?;
    schema.insert(
        "x-suwop-shell-operation-kinds".into(),
        serde_json::to_value(kinds)?,
    );
    schema.insert(
        "x-suwop-completion-effects".into(),
        serde_json::to_value(completion_effects)?,
    );
    schema.insert(
        "x-suwop-session-drain-policy".into(),
        serde_json::to_value(session_drain_policy()?)?,
    );
    std::io::stdout().write_all(serde_json::to_string_pretty(&schema)?.as_bytes())?;
    Ok(())
}
