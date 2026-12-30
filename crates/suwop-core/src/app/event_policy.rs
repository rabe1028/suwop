use super::{Event, SceneSubsystem, Session};
use crate::staged_image::StagedImageAuthority;
use crate::{domain::AssetKey, immich_live_writes::LiveResourceDestination};

#[derive(Clone, Copy)]
pub(super) enum OrdinaryGeneration<'a> {
    Keep,
    Advance,
    ConnectionChange,
    CompareProgress,
    Finished(Option<&'a Session>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OrdinaryAdmission {
    RequiresConfirmedMembership,
    RequiresConfirmedVisibilityBeforeProtection,
    AllowedWhileUncertain,
}

#[derive(Clone, Copy)]
pub(crate) enum WorkflowKind {
    Other,
    Share,
    Playback,
    CopyEdits,
    Edit,
    Revert,
    Metadata,
}

impl WorkflowKind {
    pub(crate) fn reports_workspace_cleanup(self) -> bool {
        match self {
            Self::Share | Self::Playback | Self::CopyEdits | Self::Edit | Self::Revert => true,
            Self::Other | Self::Metadata => false,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum MetadataWriteTargets<'a> {
    None,
    Keys(&'a [AssetKey]),
    LiveResources(&'a [AssetKey], &'a [LiveResourceDestination]),
    MoveReceipt(&'a str),
    RestoreRecord(&'a str),
}

pub(crate) struct EventPolicy<'a> {
    pub(super) ordinary_generation: OrdinaryGeneration<'a>,
    pub(super) ordinary_admission: OrdinaryAdmission,
    pub(crate) invalidates_locked_surface: bool,
    pub(crate) revokes_selected_proofs: bool,
    pub(crate) workflow: WorkflowKind,
    pub(crate) metadata_write_targets: MetadataWriteTargets<'a>,
}

impl EventPolicy<'_> {
    const STANDARD: Self = Self {
        ordinary_generation: OrdinaryGeneration::Keep,
        ordinary_admission: OrdinaryAdmission::RequiresConfirmedMembership,
        invalidates_locked_surface: true,
        revokes_selected_proofs: false,
        workflow: WorkflowKind::Other,
        metadata_write_targets: MetadataWriteTargets::None,
    };

    const ALLOWED_WHILE_UNCERTAIN: Self = Self {
        ordinary_admission: OrdinaryAdmission::AllowedWhileUncertain,
        ..Self::STANDARD
    };
}

impl Event {
    pub(crate) fn changes_connections(&self) -> bool {
        matches!(
            self.policy().ordinary_generation,
            OrdinaryGeneration::ConnectionChange
        )
    }

    #[deny(clippy::wildcard_enum_match_arm)]
    #[expect(
        clippy::too_many_lines,
        reason = "Keep event policy decisions in one exhaustive match"
    )]
    pub(crate) fn policy(&self) -> EventPolicy<'_> {
        match self {
            Self::Configure { .. }
            | Self::Disconnect
            | Self::AddImmichConnection { .. }
            | Self::ActivateImmichConnection { .. }
            | Self::DisconnectImmichConnection { .. }
            | Self::ConfigureAmazon { .. }
            | Self::DisconnectAmazon
            | Self::AddAmazonConnection { .. }
            | Self::ActivateAmazonConnection { .. }
            | Self::ReconnectAmazonConnection { .. }
            | Self::DisconnectAmazonConnection { .. } => EventPolicy {
                ordinary_generation: OrdinaryGeneration::ConnectionChange,
                ..EventPolicy::STANDARD
            },
            Self::ProtectedPersisted { .. } | Self::ProtectedReconciled { .. } => EventPolicy {
                ordinary_generation: OrdinaryGeneration::Advance,
                ..EventPolicy::STANDARD
            },
            Self::Progress { .. } => EventPolicy {
                ordinary_generation: OrdinaryGeneration::CompareProgress,
                ..EventPolicy::ALLOWED_WHILE_UNCERTAIN
            },
            Self::Finished { session, .. } => EventPolicy {
                ordinary_generation: OrdinaryGeneration::Finished(session.as_ref()),
                ..EventPolicy::ALLOWED_WHILE_UNCERTAIN
            },
            Self::Browse { .. }
            | Self::BrowseAlbumCandidates { .. }
            | Self::ChoosePreview { .. }
            | Self::AppleAlbumsChanged
            | Self::AppleHistoryChanged { .. }
            | Self::OriginalsExported
            | Self::AppleCheckCompleted { .. }
            | Self::AppleScanProgress { .. }
            | Self::BrowseHistory { .. } => EventPolicy {
                invalidates_locked_surface: false,
                ..EventPolicy::ALLOWED_WHILE_UNCERTAIN
            },
            Self::BrowseOrganization { .. }
            | Self::EndOrganizationBrowse
            | Self::AppleChanged
            | Self::FetchProgress { .. } => EventPolicy::ALLOWED_WHILE_UNCERTAIN,
            Self::SceneChanged { subsystem, .. } => match subsystem {
                SceneSubsystem::Protected => EventPolicy {
                    invalidates_locked_surface: false,
                    ..EventPolicy::STANDARD
                },
                SceneSubsystem::ImmichArchive | SceneSubsystem::ImmichLocked => {
                    EventPolicy::STANDARD
                }
            },
            Self::StagedImageRead { ticket, .. } | Self::StagedImagePublished { ticket, .. } => {
                match &ticket.authority {
                    StagedImageAuthority::Protected(_) => EventPolicy {
                        invalidates_locked_surface: false,
                        ..EventPolicy::STANDARD
                    },
                    StagedImageAuthority::OrdinarySelected(_)
                    | StagedImageAuthority::ImmichLocked(_) => EventPolicy::STANDARD,
                }
            }
            Self::BeginProtectedAccess { .. }
            | Self::LockProtectedAccess
            | Self::ProtectedAuthCompleted { .. }
            | Self::RequestProtectedImage { .. } => EventPolicy {
                invalidates_locked_surface: false,
                ..EventPolicy::STANDARD
            },
            Self::Refresh { .. }
            | Self::Initialize { .. }
            | Self::RecoverImmichVisibilityState { .. }
            | Self::RecoverImmichArchiveState { .. }
            | Self::InspectImmichVisibility { .. }
            | Self::PrepareImmichVisibility { .. } => EventPolicy {
                revokes_selected_proofs: true,
                ..EventPolicy::STANDARD
            },
            Self::ProtectPhotos { .. } | Self::UnprotectPhotos { .. } => EventPolicy {
                ordinary_admission: OrdinaryAdmission::RequiresConfirmedVisibilityBeforeProtection,
                revokes_selected_proofs: true,
                ..EventPolicy::STANDARD
            },
            Self::Share { .. }
            | Self::ShareCurrentImage { .. }
            | Self::ShareCurrentImages { .. } => EventPolicy {
                workflow: WorkflowKind::Share,
                ..EventPolicy::STANDARD
            },
            Self::Play { .. } => EventPolicy {
                workflow: WorkflowKind::Playback,
                ..EventPolicy::STANDARD
            },
            Self::CopyPhotoEdits { .. } => EventPolicy {
                workflow: WorkflowKind::CopyEdits,
                ..EventPolicy::STANDARD
            },
            Self::EditImage { key, .. } | Self::ResolveEditPaste { key, .. } => EventPolicy {
                workflow: WorkflowKind::Edit,
                metadata_write_targets: MetadataWriteTargets::Keys(std::slice::from_ref(key)),
                ..EventPolicy::STANDARD
            },
            Self::RevertImage { key, .. } => EventPolicy {
                workflow: WorkflowKind::Revert,
                metadata_write_targets: MetadataWriteTargets::Keys(std::slice::from_ref(key)),
                ..EventPolicy::STANDARD
            },
            Self::PastePhotoEdits { keys, .. }
            | Self::PasteSelectedPhotoEdits { anchors: keys, .. } => EventPolicy {
                workflow: WorkflowKind::Edit,
                metadata_write_targets: MetadataWriteTargets::Keys(keys),
                ..EventPolicy::STANDARD
            },
            Self::SetFavorite { keys, .. } | Self::EditMetadata { keys, .. } => EventPolicy {
                workflow: WorkflowKind::Metadata,
                metadata_write_targets: MetadataWriteTargets::Keys(keys),
                ..EventPolicy::STANDARD
            },
            Self::RestoreMetadata { operation_id, .. } => EventPolicy {
                workflow: WorkflowKind::Metadata,
                metadata_write_targets: MetadataWriteTargets::RestoreRecord(operation_id),
                ..EventPolicy::STANDARD
            },
            Self::CreateAlbum { .. } | Self::EditAlbum { .. } => EventPolicy {
                workflow: WorkflowKind::Metadata,
                ..EventPolicy::STANDARD
            },
            Self::Copy { keys, .. }
            | Self::CopyTo { keys, .. }
            | Self::Duplicate { keys, .. }
            | Self::TrashBoth { keys, .. }
            | Self::TrashApple { keys, .. }
            | Self::ChangeTrash { keys, .. }
            | Self::HideApple { keys, .. }
            | Self::PrepareImmichLivePlacement { parents: keys, .. } => EventPolicy {
                metadata_write_targets: MetadataWriteTargets::Keys(keys),
                ..EventPolicy::STANDARD
            },
            Self::EditCollection { edit, .. } => EventPolicy {
                metadata_write_targets: MetadataWriteTargets::Keys(&edit.photos),
                ..EventPolicy::STANDARD
            },
            Self::PrepareImmichLiveResourcePlacements {
                parents,
                destinations,
                ..
            } => EventPolicy {
                metadata_write_targets: MetadataWriteTargets::LiveResources(parents, destinations),
                ..EventPolicy::STANDARD
            },
            Self::CompleteMove { id, .. } => EventPolicy {
                metadata_write_targets: MetadataWriteTargets::MoveReceipt(id),
                ..EventPolicy::STANDARD
            },
            Self::RequestOrdinaryLivePairImage { .. }
            | Self::CancelOrdinaryLivePairImage { .. }
            | Self::OrdinaryLivePairImageCompleted { .. }
            | Self::RefreshOrdinaryLivePairs { .. }
            | Self::InspectImmichLivePlacement { .. }
            | Self::KeepImmichLivePlacement { .. }
            | Self::ImmichLiveRecoveryCompleted { .. }
            | Self::RefreshOrdinaryLivePair { .. }
            | Self::PlayOrdinaryLivePair { .. }
            | Self::CancelOrdinaryLivePair { .. }
            | Self::RetryOrdinaryLivePairCleanup { .. }
            | Self::OrdinaryLivePairCompleted { .. }
            | Self::SetAutoCopy { .. }
            | Self::InspectOriginals { .. }
            | Self::RepairRawStack { .. }
            | Self::DiagnoseAppleRaw { .. }
            | Self::VerifyOriginals { .. }
            | Self::CopyOriginals { .. }
            | Self::CopyNext { .. }
            | Self::SetConnectionName { .. }
            | Self::CopyToConnection { .. }
            | Self::ResolveAmazonUploads { .. }
            | Self::InspectImmichLiveResources { .. }
            | Self::ImmichLiveResourcesInspected { .. }
            | Self::RefreshImmichLocked { .. }
            | Self::ImmichLockedRefreshed { .. }
            | Self::PrepareImmichArchive { .. }
            | Self::InspectImmichArchive { .. }
            | Self::OpenImmichArchive { .. }
            | Self::CloseImmichArchive { .. }
            | Self::RetryImmichLiveCleanup { .. }
            | Self::ImmichLivePlacementCompleted { .. }
            | Self::OpenImmichLocked { .. }
            | Self::CloseImmichLocked
            | Self::RequestOrdinarySelectedImage { .. }
            | Self::CancelOrdinarySelectedImage { .. }
            | Self::CloseOrdinarySelectedScene { .. }
            | Self::OrdinarySelectedRefreshFinished { .. }
            | Self::RequestImmichLockedLive { .. }
            | Self::RetryPrivateMediaCleanup { .. }
            | Self::PrivateMediaVideoCleanupCompleted { .. }
            | Self::StopImmichLockedLive { .. }
            | Self::ExpireImmichLockedLiveAcquisition { .. }
            | Self::ImmichLockedLiveCompleted { .. }
            | Self::ImmichLockedLiveHeartbeat { .. }
            | Self::ImmichLockedLiveRenewed { .. }
            | Self::RequestImmichLockedVideo { .. }
            | Self::ExpireImmichLockedVideoAcquisition { .. }
            | Self::ImmichLockedVideoRenewalAcknowledged { .. }
            | Self::StopImmichLockedVideo { .. }
            | Self::ImmichLockedVideoPlanned { .. }
            | Self::ImmichLockedVideoRead { .. }
            | Self::ImmichLockedVideoPrepared { .. }
            | Self::RequestImmichLockedImage { .. }
            | Self::ExpireImmichLocked { .. }
            | Self::CheckImmichLockedSession { .. }
            | Self::ImmichLockedOpened { .. }
            | Self::ImmichLockedClosed { .. }
            | Self::ImmichLockedChecked { .. }
            | Self::ReconcileProtectedState { .. }
            | Self::UnhideApple { .. }
            | Self::InspectAppleVisibility { .. }
            | Self::InspectMetadata { .. }
            | Self::ReadMetadata { .. }
            | Self::InspectImport { .. }
            | Self::ImportStaged { .. }
            | Self::RefreshAlbums
            | Self::RefreshTrash { .. }
            | Self::ResolveAppleTrash { .. }
            | Self::ResolveTrash { .. }
            | Self::ToggleGalleryPhoto { .. }
            | Self::SelectGalleryPhotos { .. }
            | Self::ApplySelection { .. }
            | Self::ChangeSelection { .. }
            | Self::ClearGallerySelection
            | Self::BrowseOrganizationPeople
            | Self::OrganizationPeopleFinished { .. }
            | Self::SharedIndex { .. }
            | Self::AppleHints { .. }
            | Self::AppleHinted { .. }
            | Self::ScopedCloud { .. }
            | Self::ScopedCloudFinished { .. }
            | Self::AutoIndex { .. }
            | Self::AutoIndexed { .. }
            | Self::Index { .. }
            | Self::ForgetUploadRecord { .. }
            | Self::ForgetUploadIntent { .. }
            | Self::PrivateMediaKeyCaptured { .. }
            | Self::ImmichVisibilityPrepared { .. }
            | Self::ImmichVisibilityFinished { .. } => EventPolicy::STANDARD,
        }
    }
}
