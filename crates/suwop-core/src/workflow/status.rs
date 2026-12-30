use crate::{app::Event, trash::TrashAction};

/// Describe the requested operation before its first effect. Later progress events
/// report observed stages; never infer a download or decode from an opaque native wait.
#[deny(clippy::wildcard_enum_match_arm)]
#[expect(
    clippy::too_many_lines,
    reason = "Keep the classification in one exhaustive match"
)]
pub(crate) fn initial_status(event: &Event) -> &'static str {
    match event {
        Event::Initialize { .. } => "保存したライブラリを読み込み中…",
        Event::Refresh { .. } => "写真の一覧を更新中…",
        Event::Configure { .. } => "Immich への接続を確認中…",
        Event::Disconnect => "Immich の接続を解除中…",
        Event::Index { .. } => "写真の検索索引を作成中…",
        Event::ForgetUploadRecord { .. } | Event::ForgetUploadIntent { .. } => {
            "転送のローカル記録を削除中…"
        }
        Event::SetFavorite { value: true, .. } => "お気に入りに追加中…",
        Event::SetFavorite { value: false, .. } => "お気に入りから解除中…",
        Event::EditImage { .. } => "編集用の画像を準備中…",
        Event::CopyPhotoEdits { .. } => "写真の編集内容をコピー中…",
        Event::PastePhotoEdits { .. } | Event::PasteSelectedPhotoEdits { .. } => {
            "写真に編集内容を適用中…"
        }
        Event::ResolveEditPaste { .. } => "編集の適用結果を確認中…",
        Event::RevertImage { .. } => "写真の編集を元に戻しています…",
        Event::Share { .. } => "原本の共有用ファイルを準備中…",
        Event::ShareCurrentImage { .. } | Event::ShareCurrentImages { .. } => {
            "現在の静止画の共有用ファイルを準備中…"
        }
        Event::Play { .. } => "再生用の原本を準備中…",
        Event::RefreshAlbums => "アルバムの一覧を更新中…",
        Event::RefreshTrash { .. } => "ゴミ箱の一覧を更新中…",
        Event::TrashBoth { .. } => "両方の原本を確認中…",
        Event::TrashApple { .. } => "Apple Photos の削除を準備中…",
        Event::ResolveAppleTrash { .. } | Event::ResolveTrash { .. } => "削除・復元の結果を確認中…",
        Event::ChangeTrash {
            action: TrashAction::Trash,
            ..
        } => "写真をゴミ箱に移動中…",
        Event::ChangeTrash {
            action: TrashAction::Restore,
            ..
        } => "写真をゴミ箱から復元中…",
        Event::CreateAlbum { .. } => "アルバムを作成中…",
        Event::EditAlbum { .. } => "アルバムを更新中…",
        Event::ConfigureAmazon { .. }
        | Event::AddAmazonConnection { .. }
        | Event::ReconnectAmazonConnection { .. } => "Amazon Photosへの接続を確認中…",
        Event::DisconnectAmazon | Event::DisconnectAmazonConnection { .. } => {
            "Amazon Photosの接続を解除中…"
        }
        Event::ActivateAmazonConnection { .. } => "Amazon Photosの操作先を切り替え中…",
        Event::AddImmichConnection { .. } => "Immich の接続先を確認中…",
        Event::ActivateImmichConnection { .. } => "Immich の接続先を切り替え中…",
        Event::DisconnectImmichConnection { .. } => "Immich の接続先を解除中…",
        Event::SetAutoCopy { .. } => "自動コピーの設定を保存中…",
        Event::CopyNext { .. } => "Apple Photosの原本を確認中…",
        Event::SetConnectionName { .. } => "保存先の表示名を保存中…",
        Event::ResolveAmazonUploads { .. } => "Amazon Photosの保存結果を照合中…",
        Event::RepairRawStack { .. } => "原本を確認してスタックを作成中…",
        Event::InspectOriginals { .. } | Event::DiagnoseAppleRaw { .. } => {
            "Apple と Immich の原本を照合中…"
        }
        Event::VerifyOriginals { .. } => "保存済みの原本を再確認中…",
        Event::CopyOriginals { .. }
        | Event::Copy { .. }
        | Event::CopyTo { .. }
        | Event::CopyToConnection { .. } => "写真の転送元を確認中…",
        Event::CompleteMove { .. } => "移動の検証と転送元の削除を進めています…",
        Event::HideApple { .. } => "Apple Photos の非表示変更を準備中…",
        Event::UnhideApple { .. } => "Apple Photos の再表示を準備中…",
        Event::InspectAppleVisibility { .. } => "Apple Photos の表示状態を確認中…",
        Event::RequestOrdinaryLivePairImage { .. }
        | Event::CancelOrdinaryLivePairImage { .. }
        | Event::OrdinaryLivePairImageCompleted { .. }
        | Event::RefreshOrdinaryLivePairs { .. }
        | Event::PrepareImmichLiveResourcePlacements { .. }
        | Event::InspectImmichLivePlacement { .. }
        | Event::KeepImmichLivePlacement { .. }
        | Event::ImmichLiveRecoveryCompleted { .. }
        | Event::RefreshOrdinaryLivePair { .. }
        | Event::PlayOrdinaryLivePair { .. }
        | Event::CancelOrdinaryLivePair { .. }
        | Event::RetryOrdinaryLivePairCleanup { .. }
        | Event::OrdinaryLivePairCompleted { .. }
        | Event::InspectImmichLiveResources { .. }
        | Event::ImmichLiveResourcesInspected { .. }
        | Event::RefreshImmichLocked { .. }
        | Event::ImmichLockedRefreshed { .. }
        | Event::PrepareImmichArchive { .. }
        | Event::InspectImmichArchive { .. }
        | Event::RecoverImmichArchiveState { .. }
        | Event::OpenImmichArchive { .. }
        | Event::CloseImmichArchive { .. }
        | Event::PrepareImmichLivePlacement { .. }
        | Event::RetryImmichLiveCleanup { .. }
        | Event::ImmichLivePlacementCompleted { .. }
        | Event::PrepareImmichVisibility { .. }
        | Event::InspectImmichVisibility { .. }
        | Event::RecoverImmichVisibilityState { .. }
        | Event::OpenImmichLocked { .. }
        | Event::CloseImmichLocked
        | Event::RequestOrdinarySelectedImage { .. }
        | Event::CancelOrdinarySelectedImage { .. }
        | Event::CloseOrdinarySelectedScene { .. }
        | Event::OrdinarySelectedRefreshFinished { .. }
        | Event::RequestImmichLockedLive { .. }
        | Event::RetryPrivateMediaCleanup { .. }
        | Event::PrivateMediaVideoCleanupCompleted { .. }
        | Event::StopImmichLockedLive { .. }
        | Event::ExpireImmichLockedLiveAcquisition { .. }
        | Event::ImmichLockedLiveCompleted { .. }
        | Event::ImmichLockedLiveHeartbeat { .. }
        | Event::ImmichLockedLiveRenewed { .. }
        | Event::RequestImmichLockedVideo { .. }
        | Event::ExpireImmichLockedVideoAcquisition { .. }
        | Event::ImmichLockedVideoRenewalAcknowledged { .. }
        | Event::StopImmichLockedVideo { .. }
        | Event::ImmichLockedVideoPlanned { .. }
        | Event::ImmichLockedVideoRead { .. }
        | Event::ImmichLockedVideoPrepared { .. }
        | Event::RequestImmichLockedImage { .. }
        | Event::ExpireImmichLocked { .. }
        | Event::CheckImmichLockedSession { .. }
        | Event::ImmichLockedOpened { .. }
        | Event::ImmichLockedClosed { .. }
        | Event::ImmichLockedChecked { .. }
        | Event::BeginProtectedAccess { .. }
        | Event::LockProtectedAccess
        | Event::ReconcileProtectedState { .. }
        | Event::ProtectedReconciled { .. }
        | Event::ProtectPhotos { .. }
        | Event::UnprotectPhotos { .. }
        | Event::SceneChanged { .. }
        | Event::StagedImageRead { .. }
        | Event::StagedImagePublished { .. }
        | Event::RequestProtectedImage { .. }
        | Event::ProtectedAuthCompleted { .. }
        | Event::ProtectedPersisted { .. }
        | Event::ChoosePreview { .. }
        | Event::EditMetadata { .. }
        | Event::InspectMetadata { .. }
        | Event::ReadMetadata { .. }
        | Event::RestoreMetadata { .. }
        | Event::EditCollection { .. }
        | Event::InspectImport { .. }
        | Event::ImportStaged { .. }
        | Event::Duplicate { .. }
        | Event::BrowseAlbumCandidates { .. }
        | Event::ToggleGalleryPhoto { .. }
        | Event::SelectGalleryPhotos { .. }
        | Event::ApplySelection { .. }
        | Event::ChangeSelection { .. }
        | Event::ClearGallerySelection
        | Event::BrowseOrganizationPeople
        | Event::OrganizationPeopleFinished { .. }
        | Event::EndOrganizationBrowse
        | Event::BrowseHistory { .. }
        | Event::BrowseOrganization { .. }
        | Event::Browse { .. }
        | Event::AppleChanged
        | Event::AppleAlbumsChanged
        | Event::AppleHistoryChanged { .. }
        | Event::SharedIndex { .. }
        | Event::AppleHints { .. }
        | Event::AppleHinted { .. }
        | Event::ScopedCloud { .. }
        | Event::ScopedCloudFinished { .. }
        | Event::AutoIndex { .. }
        | Event::AutoIndexed { .. }
        | Event::OriginalsExported
        | Event::AppleCheckCompleted { .. }
        | Event::PrivateMediaKeyCaptured { .. }
        | Event::ImmichVisibilityPrepared { .. }
        | Event::ImmichVisibilityFinished { .. }
        | Event::FetchProgress { .. }
        | Event::AppleScanProgress { .. }
        | Event::Progress { .. }
        | Event::Finished { .. } => "操作を確認中…",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_without_a_specific_status_keep_the_generic_status() {
        for event in [
            Event::AppleChanged,
            Event::InspectImport {
                id: "import".into(),
            },
            Event::FetchProgress {
                status: "fetching".into(),
            },
        ] {
            assert_eq!(initial_status(&event), "操作を確認中…", "{event:?}");
        }
    }

    #[test]
    fn sharing_and_favorite_operations_have_distinct_truthful_statuses() {
        assert_eq!(
            initial_status(&Event::Share {
                keys: vec![],
                id: "share".into()
            }),
            "原本の共有用ファイルを準備中…"
        );
        assert_eq!(
            initial_status(&Event::SetFavorite {
                keys: vec![],
                value: true,
                expected_apple: vec![]
            }),
            "お気に入りに追加中…"
        );
        assert_eq!(
            initial_status(&Event::SetFavorite {
                keys: vec![],
                value: false,
                expected_apple: vec![]
            }),
            "お気に入りから解除中…"
        );
    }
}
