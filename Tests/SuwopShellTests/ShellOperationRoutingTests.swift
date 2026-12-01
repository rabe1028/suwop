import SuwopShell
import Testing

@Test func shellOperationRoutesMatchMain() throws {
    let tags = expectedRoutes.values.flatMap(\.self)
    #expect(Set(tags).count == tags.count)
    #expect(Set(tags) == Set(ShellOperation.Kind.allCases.map(\.rawValue)))
    for (route, tags) in expectedRoutes {
        for tag in tags {
            let operation = try JSONValue.object(["type": .string(tag)]).decode(ShellOperation.self)
            let kind = try #require(operation.kind)
            #expect(kind.appleShellRoute == route, "\(tag)")
        }
    }
}

private let expectedRoutes: [AppleShellRoute: [String]] = [
    .transferDeletion: ["httpDeletion"],
    .amazonUpload: ["amazonUpload"],
    .randomId: ["randomId"],
    .wait: ["wait"],
    .confirmUploadResume: ["confirmUploadResume"],
    .confirmTrash: ["confirmTrash"],
    .confirmForgetUpload: ["confirmForgetUpload"],
    .confirmForgetUploadIntent: ["confirmForgetUploadIntent"],
    .inspectCurrentImage: ["inspectCurrentImage"],
    .inspectImageEncoding: ["inspectImageEncoding"],
    .renderCurrentImage: ["renderCurrentImage"],
    .readCredential: ["readCredential"],
    .amazon: [
        "amazonHttp", "amazonHashFile", "removeAmazonCredential",
    ],
    .livePair: [
        "readOrdinaryLivePairImage", "publishOrdinaryLivePairImage", "releaseOrdinaryLivePairImage",
        "beginOrdinaryLivePairRead", "ordinaryLivePairReadHttp", "playOrdinaryLivePairRead",
        "endOrdinaryLivePairRead", "confirmImmichLiveKeep", "confirmImmichLivePlacement",
        "capturePrivateMediaBatch", "drainCapturedPrivateMediaBatch",
    ],
    .appleJournal: [
        "confirmImmichArchive", "confirmImmichVisibility", "confirmAppleVisibility", "appleVisibilityApply",
        "appleVisibilityInspect", "confirmAppleTrash", "appleTrashApply", "appleTrashInspect",
    ],
    .state: [
        "readState", "readStateVersioned", "persist", "persistIfCurrent",
    ],
    .protectedPhotos: [
        "authenticateProtected", "readProtectedImage", "publishProtectedImage", "releaseProtectedImages",
        "releaseProtectedImage",
    ],
    .immichLocked: [
        "readImmichLockedImage", "publishImmichLockedImage", "releaseImmichLockedImages",
        "releaseImmichLockedImage", "scheduleImmichLockedExpiry", "scheduleImmichLockedCheck",
        "inspectImmichLockedVideoStorage", "readImmichLockedVideo", "prepareImmichLockedVideo",
        "releaseImmichLockedVideo", "releaseImmichLockedVideos", "retireImmichLockedVideoPending",
        "renewImmichLockedVideoAcquisition", "scheduleImmichLockedVideoAcquisitionExpiry",
        "quiesceImmichLockedVideo", "inspectImmichLockedLiveStorage", "readImmichLockedLiveMember",
        "prepareImmichLockedLive", "renewImmichLockedLiveAcquisition", "scheduleImmichLockedLiveAcquisitionExpiry",
        "publishImmichLockedLive", "releaseImmichLockedLive", "releaseImmichLockedLives", "quiesceImmichLockedLive",
        "capturePrivateMediaKey", "drainCapturedPrivateMedia",
    ],
    .ordinarySelected: [
        "readOrdinarySelectedImage", "publishOrdinarySelectedImage", "releaseOrdinarySelectedImage",
        "releaseOrdinarySelectedImages",
    ],
    .credential: ["saveCredential", "removeCredential"],
    .externalImport: [
        "importHttp", "stageImportFiles", "resolveImportResource", "releaseImportStaging", "appleImportStaged",
        "appleImportReadback",
    ],
    .file: [
        "sharingWorkspace", "workspace", "cleanup", "copyFile", "shareFiles", "playMedia",
    ],
    .photo: [
        "appleScan", "appleExport", "appleImport", "appleTrash", "appleFavorite", "appleCurrentImage",
        "appleCurrentMedia", "prepareCurrentLive", "prepareCurrentMovie", "inspectCurrentMediaFile",
        "appleMetadata", "appleMetadataObserve", "appleMetadataVerified", "appleMetadataBatchVerified",
    ],
    .album: [
        "appleAlbums", "appleAlbumCreate", "appleAlbumEdit", "appleCollectionEdit",
    ],
    .hashFile: ["hashFile"],
    .http: ["http"],
    .editing: [
        "appleEditOpen", "appleEditSave", "appleEditClose", "editImage", "appleReversionInspect", "appleRevert",
        "confirmReversion", "confirmPasteEdits", "appleEditInspect",
    ],
]
