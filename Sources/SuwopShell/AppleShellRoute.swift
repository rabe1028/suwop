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
    case amazon(Amazon)
    case livePair(LivePair)
    case appleJournal(AppleJournal)
    case state(State)
    case protectedPhotos(ProtectedPhotos)
    case immichLocked(ImmichLocked)
    case ordinarySelected(OrdinarySelected)
    case credential(Credential)
    case externalImport(ExternalImport)
    case file(File)
    case photo(Photo)
    case album(Album)
    case hashFile
    case http
    case editing(Editing)

    public enum Amazon: Hashable, Sendable {
        case amazonHttp
        case amazonHashFile
        case removeAmazonCredential
    }

    public enum LivePair: Hashable, Sendable {
        case image(LivePairImage)
        case playback(LivePairPlayback)
        case batch(PrivateMediaBatch)
        case confirmImmichLiveKeep
        case confirmImmichLivePlacement
    }

    public enum LivePairImage: Hashable, Sendable {
        case readOrdinaryLivePairImage
        case publishOrdinaryLivePairImage
        case releaseOrdinaryLivePairImage
    }

    public enum LivePairPlayback: Hashable, Sendable {
        case beginOrdinaryLivePairRead
        case ordinaryLivePairReadHttp
        case playOrdinaryLivePairRead
        case endOrdinaryLivePairRead
    }

    public enum PrivateMediaBatch: Hashable, Sendable {
        case capturePrivateMediaBatch
        case drainCapturedPrivateMediaBatch
    }

    public enum AppleJournal: Hashable, Sendable {
        case confirmImmichArchive
        case confirmImmichVisibility
        case confirmAppleVisibility
        case appleVisibilityApply
        case appleVisibilityInspect
        case confirmAppleTrash
        case appleTrashApply
        case appleTrashInspect
    }

    public enum State: Hashable, Sendable {
        case readState
        case readStateVersioned
        case persist
        case persistIfCurrent
    }

    public enum ProtectedPhotos: Hashable, Sendable {
        case authenticateProtected
        case readProtectedImage
        case publishProtectedImage
        case releaseProtectedImages
        case releaseProtectedImage
    }

    public enum ImmichLocked: Hashable, Sendable {
        case video(LockedVideo)
        case live(LockedLive)
        case readImmichLockedImage
        case publishImmichLockedImage
        case releaseImmichLockedImages
        case releaseImmichLockedImage
        case scheduleImmichLockedExpiry
        case scheduleImmichLockedCheck
        case capturePrivateMediaKey
        case drainCapturedPrivateMedia
    }

    public enum LockedVideo: Hashable, Sendable {
        case inspectImmichLockedVideoStorage
        case readImmichLockedVideo
        case prepareImmichLockedVideo
        case releaseImmichLockedVideo
        case releaseImmichLockedVideos
        case retireImmichLockedVideoPending
        case renewImmichLockedVideoAcquisition
        case scheduleAcquisitionExpiry
        case quiesceImmichLockedVideo
    }

    public enum LockedLive: Hashable, Sendable {
        case inspectImmichLockedLiveStorage
        case readImmichLockedLiveMember
        case prepareImmichLockedLive
        case renewImmichLockedLiveAcquisition
        case scheduleAcquisitionExpiry
        case publishImmichLockedLive
        case releaseImmichLockedLive
        case releaseImmichLockedLives
        case quiesceImmichLockedLive
    }

    public enum OrdinarySelected: Hashable, Sendable {
        case readOrdinarySelectedImage
        case publishOrdinarySelectedImage
        case releaseOrdinarySelectedImage
        case releaseOrdinarySelectedImages
    }

    public enum Credential: Hashable, Sendable {
        case saveCredential
        case removeCredential
    }

    public enum ExternalImport: Hashable, Sendable {
        case importHttp
        case stageImportFiles
        case resolveImportResource
        case releaseImportStaging
        case appleImportStaged
        case appleImportReadback
    }

    public enum File: Hashable, Sendable {
        case sharingWorkspace
        case workspace
        case cleanup
        case copyFile
        case shareFiles
        case playMedia
    }

    public enum Photo: Hashable, Sendable {
        case appleScan
        case library(PhotoLibrary)
        case appleCurrentImage
        case appleCurrentMedia
        case prepareCurrentLive
        case prepareCurrentMovie
        case inspectCurrentMediaFile
        case appleMetadataObserve
        case appleMetadataBatchVerified
    }

    public enum PhotoLibrary: Hashable, Sendable {
        case appleExport
        case appleImport
        case appleTrash
        case appleFavorite
    }

    public enum Album: Hashable, Sendable {
        case appleAlbums
        case appleAlbumCreate
        case appleAlbumEdit
        case appleCollectionEdit
    }

    public enum Editing: Hashable, Sendable {
        case appleEditOpen
        case appleEditSave
        case appleEditClose
        case editImage
        case appleReversionInspect
        case appleRevert
        case confirmReversion
        case confirmPasteEdits
        case appleEditInspect
    }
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
        case .amazonHttp: .amazon(.amazonHttp)
        case .amazonHashFile: .amazon(.amazonHashFile)
        case .removeAmazonCredential: .amazon(.removeAmazonCredential)
        case .readOrdinaryLivePairImage: .livePair(.image(.readOrdinaryLivePairImage))
        case .publishOrdinaryLivePairImage: .livePair(.image(.publishOrdinaryLivePairImage))
        case .releaseOrdinaryLivePairImage: .livePair(.image(.releaseOrdinaryLivePairImage))
        case .beginOrdinaryLivePairRead: .livePair(.playback(.beginOrdinaryLivePairRead))
        case .ordinaryLivePairReadHttp: .livePair(.playback(.ordinaryLivePairReadHttp))
        case .playOrdinaryLivePairRead: .livePair(.playback(.playOrdinaryLivePairRead))
        case .endOrdinaryLivePairRead: .livePair(.playback(.endOrdinaryLivePairRead))
        case .confirmImmichLiveKeep: .livePair(.confirmImmichLiveKeep)
        case .confirmImmichLivePlacement: .livePair(.confirmImmichLivePlacement)
        case .capturePrivateMediaBatch: .livePair(.batch(.capturePrivateMediaBatch))
        case .drainCapturedPrivateMediaBatch: .livePair(.batch(.drainCapturedPrivateMediaBatch))
        case .confirmImmichArchive: .appleJournal(.confirmImmichArchive)
        case .confirmImmichVisibility: .appleJournal(.confirmImmichVisibility)
        case .confirmAppleVisibility: .appleJournal(.confirmAppleVisibility)
        case .appleVisibilityApply: .appleJournal(.appleVisibilityApply)
        case .appleVisibilityInspect: .appleJournal(.appleVisibilityInspect)
        case .confirmAppleTrash: .appleJournal(.confirmAppleTrash)
        case .appleTrashApply: .appleJournal(.appleTrashApply)
        case .appleTrashInspect: .appleJournal(.appleTrashInspect)
        case .readState: .state(.readState)
        case .readStateVersioned: .state(.readStateVersioned)
        case .persist: .state(.persist)
        case .persistIfCurrent: .state(.persistIfCurrent)
        case .authenticateProtected: .protectedPhotos(.authenticateProtected)
        case .readProtectedImage: .protectedPhotos(.readProtectedImage)
        case .publishProtectedImage: .protectedPhotos(.publishProtectedImage)
        case .releaseProtectedImages: .protectedPhotos(.releaseProtectedImages)
        case .releaseProtectedImage: .protectedPhotos(.releaseProtectedImage)
        case .readImmichLockedImage: .immichLocked(.readImmichLockedImage)
        case .publishImmichLockedImage: .immichLocked(.publishImmichLockedImage)
        case .releaseImmichLockedImages: .immichLocked(.releaseImmichLockedImages)
        case .releaseImmichLockedImage: .immichLocked(.releaseImmichLockedImage)
        case .scheduleImmichLockedExpiry: .immichLocked(.scheduleImmichLockedExpiry)
        case .scheduleImmichLockedCheck: .immichLocked(.scheduleImmichLockedCheck)
        case .inspectImmichLockedVideoStorage: .immichLocked(.video(.inspectImmichLockedVideoStorage))
        case .readImmichLockedVideo: .immichLocked(.video(.readImmichLockedVideo))
        case .prepareImmichLockedVideo: .immichLocked(.video(.prepareImmichLockedVideo))
        case .releaseImmichLockedVideo: .immichLocked(.video(.releaseImmichLockedVideo))
        case .releaseImmichLockedVideos: .immichLocked(.video(.releaseImmichLockedVideos))
        case .retireImmichLockedVideoPending: .immichLocked(.video(.retireImmichLockedVideoPending))
        case .renewImmichLockedVideoAcquisition: .immichLocked(.video(.renewImmichLockedVideoAcquisition))
        case .scheduleImmichLockedVideoAcquisitionExpiry: .immichLocked(
                .video(.scheduleAcquisitionExpiry)
            )
        case .quiesceImmichLockedVideo: .immichLocked(.video(.quiesceImmichLockedVideo))
        case .inspectImmichLockedLiveStorage: .immichLocked(.live(.inspectImmichLockedLiveStorage))
        case .readImmichLockedLiveMember: .immichLocked(.live(.readImmichLockedLiveMember))
        case .prepareImmichLockedLive: .immichLocked(.live(.prepareImmichLockedLive))
        case .renewImmichLockedLiveAcquisition: .immichLocked(.live(.renewImmichLockedLiveAcquisition))
        case .scheduleImmichLockedLiveAcquisitionExpiry: .immichLocked(
                .live(.scheduleAcquisitionExpiry)
            )
        case .publishImmichLockedLive: .immichLocked(.live(.publishImmichLockedLive))
        case .releaseImmichLockedLive: .immichLocked(.live(.releaseImmichLockedLive))
        case .releaseImmichLockedLives: .immichLocked(.live(.releaseImmichLockedLives))
        case .quiesceImmichLockedLive: .immichLocked(.live(.quiesceImmichLockedLive))
        case .capturePrivateMediaKey: .immichLocked(.capturePrivateMediaKey)
        case .drainCapturedPrivateMedia: .immichLocked(.drainCapturedPrivateMedia)
        case .readOrdinarySelectedImage: .ordinarySelected(.readOrdinarySelectedImage)
        case .publishOrdinarySelectedImage: .ordinarySelected(.publishOrdinarySelectedImage)
        case .releaseOrdinarySelectedImage: .ordinarySelected(.releaseOrdinarySelectedImage)
        case .releaseOrdinarySelectedImages: .ordinarySelected(.releaseOrdinarySelectedImages)
        case .saveCredential: .credential(.saveCredential)
        case .removeCredential: .credential(.removeCredential)
        case .importHttp: .externalImport(.importHttp)
        case .stageImportFiles: .externalImport(.stageImportFiles)
        case .resolveImportResource: .externalImport(.resolveImportResource)
        case .releaseImportStaging: .externalImport(.releaseImportStaging)
        case .appleImportStaged: .externalImport(.appleImportStaged)
        case .appleImportReadback: .externalImport(.appleImportReadback)
        case .sharingWorkspace: .file(.sharingWorkspace)
        case .workspace: .file(.workspace)
        case .cleanup: .file(.cleanup)
        case .copyFile: .file(.copyFile)
        case .shareFiles: .file(.shareFiles)
        case .playMedia: .file(.playMedia)
        case .appleScan: .photo(.appleScan)
        case .appleExport: .photo(.library(.appleExport))
        case .appleImport: .photo(.library(.appleImport))
        case .appleTrash: .photo(.library(.appleTrash))
        case .appleFavorite: .photo(.library(.appleFavorite))
        case .appleCurrentImage: .photo(.appleCurrentImage)
        case .appleCurrentMedia: .photo(.appleCurrentMedia)
        case .prepareCurrentLive: .photo(.prepareCurrentLive)
        case .prepareCurrentMovie: .photo(.prepareCurrentMovie)
        case .inspectCurrentMediaFile: .photo(.inspectCurrentMediaFile)
        case .appleMetadataObserve: .photo(.appleMetadataObserve)
        case .appleMetadataBatchVerified: .photo(.appleMetadataBatchVerified)
        case .appleAlbums: .album(.appleAlbums)
        case .appleAlbumCreate: .album(.appleAlbumCreate)
        case .appleAlbumEdit: .album(.appleAlbumEdit)
        case .appleCollectionEdit: .album(.appleCollectionEdit)
        case .hashFile: .hashFile
        case .http: .http
        case .appleEditOpen: .editing(.appleEditOpen)
        case .appleEditSave: .editing(.appleEditSave)
        case .appleEditClose: .editing(.appleEditClose)
        case .editImage: .editing(.editImage)
        case .appleReversionInspect: .editing(.appleReversionInspect)
        case .appleRevert: .editing(.appleRevert)
        case .confirmReversion: .editing(.confirmReversion)
        case .confirmPasteEdits: .editing(.confirmPasteEdits)
        case .appleEditInspect: .editing(.appleEditInspect)
        }
    }
}
