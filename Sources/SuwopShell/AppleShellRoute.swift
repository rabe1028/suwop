public enum AppleShellRoute: Hashable, Sendable {
    case transferDeletion
    case amazonUpload
    case randomId
    case wait
    case confirmUploadResume
    case confirmTrash
    case confirmForgetUpload
    case confirmForgetUploadIntent
    case inspectCurrentImage
    case inspectImageEncoding
    case renderCurrentImage
    case readCredential
    case amazon
    case livePair
    case appleJournal
    case state
    case protectedPhotos
    case immichLocked
    case ordinarySelected
    case credential
    case externalImport
    case file
    case photo
    case album
    case hashFile
    case http
    case editing
}

public extension ShellOperation.Kind {
    var appleShellRoute: AppleShellRoute {
        switch self {
        case .httpDeletion: .transferDeletion
        case .amazonUpload: .amazonUpload
        case .randomId: .randomId
        case .wait: .wait
        case .confirmUploadResume: .confirmUploadResume
        case .confirmTrash: .confirmTrash
        case .confirmForgetUpload: .confirmForgetUpload
        case .confirmForgetUploadIntent: .confirmForgetUploadIntent
        case .inspectCurrentImage: .inspectCurrentImage
        case .inspectImageEncoding: .inspectImageEncoding
        case .renderCurrentImage: .renderCurrentImage
        case .readCredential: .readCredential
        case .amazonHttp, .amazonHashFile, .removeAmazonCredential: .amazon
        case .readOrdinaryLivePairImage, .publishOrdinaryLivePairImage, .releaseOrdinaryLivePairImage,
             .beginOrdinaryLivePairRead, .ordinaryLivePairReadHttp, .playOrdinaryLivePairRead, .endOrdinaryLivePairRead,
             .confirmImmichLiveKeep, .confirmImmichLivePlacement, .capturePrivateMediaBatch,
             .drainCapturedPrivateMediaBatch:
            .livePair
        case .confirmImmichArchive, .confirmImmichVisibility, .confirmAppleVisibility, .appleVisibilityApply,
             .appleVisibilityInspect, .confirmAppleTrash, .appleTrashApply, .appleTrashInspect:
            .appleJournal
        case .readState, .readStateVersioned, .persist, .persistIfCurrent: .state
        case .authenticateProtected, .readProtectedImage, .publishProtectedImage, .releaseProtectedImages,
             .releaseProtectedImage:
            .protectedPhotos
        case .readImmichLockedImage, .publishImmichLockedImage, .releaseImmichLockedImages, .releaseImmichLockedImage,
             .scheduleImmichLockedExpiry, .scheduleImmichLockedCheck, .inspectImmichLockedVideoStorage,
             .readImmichLockedVideo, .prepareImmichLockedVideo, .releaseImmichLockedVideo, .releaseImmichLockedVideos,
             .retireImmichLockedVideoPending, .renewImmichLockedVideoAcquisition,
             .scheduleImmichLockedVideoAcquisitionExpiry, .quiesceImmichLockedVideo, .inspectImmichLockedLiveStorage,
             .readImmichLockedLiveMember, .prepareImmichLockedLive, .renewImmichLockedLiveAcquisition,
             .scheduleImmichLockedLiveAcquisitionExpiry, .publishImmichLockedLive, .releaseImmichLockedLive,
             .releaseImmichLockedLives, .quiesceImmichLockedLive, .capturePrivateMediaKey, .drainCapturedPrivateMedia:
            .immichLocked
        case .readOrdinarySelectedImage, .publishOrdinarySelectedImage, .releaseOrdinarySelectedImage,
             .releaseOrdinarySelectedImages:
            .ordinarySelected
        case .saveCredential, .removeCredential: .credential
        case .importHttp, .stageImportFiles, .resolveImportResource, .releaseImportStaging, .appleImportStaged,
             .appleImportReadback:
            .externalImport
        case .sharingWorkspace, .workspace, .cleanup, .copyFile, .shareFiles, .playMedia: .file
        case .appleScan, .appleExport, .appleImport, .appleTrash, .appleFavorite, .appleCurrentImage,
             .appleCurrentMedia, .prepareCurrentLive, .prepareCurrentMovie, .inspectCurrentMediaFile, .appleMetadata,
             .appleMetadataObserve, .appleMetadataVerified, .appleMetadataBatchVerified:
            .photo
        case .appleAlbums, .appleAlbumCreate, .appleAlbumEdit, .appleCollectionEdit: .album
        case .hashFile: .hashFile
        case .http: .http
        case .appleEditOpen, .appleEditSave, .appleEditClose, .editImage, .appleReversionInspect, .appleRevert,
             .confirmReversion, .confirmPasteEdits, .appleEditInspect:
            .editing
        }
    }
}
