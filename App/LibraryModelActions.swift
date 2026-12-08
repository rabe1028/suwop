import Foundation
import SuwopShell

struct LibraryDeferredRefreshes {
    var library = false
    var observer = false
    var observerAlbums = false
    var albums = false
    var trash = false
}

extension LibraryModel {
    var editClipboard: EditClipboard? {
        view?.state.editClipboard
    }

    var pendingEditPastes: [PendingEditPaste] {
        view?.state.pendingEditPastes ?? []
    }

    var browser: BrowserView? {
        view?.browser
    }

    var albums: [AlbumView] {
        view?.albums ?? []
    }

    var selectedGalleryKeys: Set<AssetKey> {
        Set(view?.gallerySelection.keys ?? [])
    }

    var selectedGalleryPhotos: [UnifiedPhoto] {
        let selected = presentationIndex?.selectedPhotoIDs ?? []
        return photos.filter { selected.contains($0.id) }
    }

    func isGallerySelected(_ photo: UnifiedPhoto) -> Bool {
        presentationIndex?.selectedPhotoIDs.contains(photo.id) == true
    }

    func favorite(_ photos: [UnifiedPhoto], value: Bool) {
        do {
            let keys = Set(photos.flatMap { operationKeys($0) })
            let expectedApple = photos.flatMap(\.assets)
                .filter { $0.key.provider == .apple && keys.contains($0.key) }
                .map { AppleFavoriteWitness(isFavorite: $0.isFavorite, key: $0.key, revision: $0.revision) }
            try send([
                "type": .string("setFavorite"),
                "keys": .from(Array(keys)),
                "value": .bool(value),
                "expectedApple": .from(expectedApple),
            ])
        } catch { errorMessage = error.localizedDescription }
    }

    func share(_ photos: [UnifiedPhoto]) {
        do {
            try send([
                "type": .string("share"),
                "keys": .from(Array(Set(photos.flatMap { operationKeys($0) }))),
                "id": .string(UUID().uuidString),
            ])
        } catch { errorMessage = error.localizedDescription }
    }

    func previewChoices(_ photo: UnifiedPhoto) -> [PreviewChoice] {
        view?.previewChoices[photo.id] ?? []
    }

    func displayedSource(_ photo: UnifiedPhoto) -> PreviewChoice? {
        previewChoices(photo).first(where: \.selected)
    }

    func previewIdentifier(_ photo: UnifiedPhoto) -> String {
        "\(thumbnailGeneration)|\(displayedSource(photo)?.cacheId ?? "unavailable")"
    }

    var pendingUploads: [PendingUpload] {
        view?.state.pendingUploads ?? []
    }

    var uploadIntents: [UploadIntent] {
        view?.state.uploadIntents ?? []
    }

    func forgetUploadIntent(_ upload: UploadIntent) {
        send([
            "type": .string("forgetUploadIntent"),
            "scope": .string(upload.scope),
            "token": .string(upload.token),
        ])
    }

    func forgetUploadRecord(_ upload: PendingUpload) {
        do {
            try send(["type": .string("forgetUploadRecord"), "key": .from(upload.key)])
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    var connection: ConnectionSettings? {
        view?.state.connection
    }

    var remoteVersion: Version? {
        view?.remoteVersion
    }

    var serverVersion: String? {
        view?.serverVersion
    }

    func operationKeys(_ photo: UnifiedPhoto) -> [AssetKey] {
        photo.assets.map(\.key).filter { presentationIndex?.operationKeys.contains($0) == true }
    }

    func refreshTrash(preservingError: Bool = true) {
        if isBusy {
            deferredRefreshes.trash = true
        } else {
            send(
                ["type": .string("refreshTrash"), "now": .number(Date().timeIntervalSince1970)],
                preservingError: preservingError
            )
        }
    }

    func refreshAfterAppleTrash() {
        deferredRefreshes.library = true
    }

    func refreshAfterAppleVisibility() {
        deferredRefreshes.library = true
    }

    func refresh(requestPermission: Bool = false, preservingError: Bool = false) {
        send(Self.refreshEvent(requestPermission: requestPermission), preservingError: preservingError)
    }

    static func refreshEvent(requestPermission: Bool = false) -> [String: JSONValue] {
        [
            "type": .string("refresh"),
            "permission": .bool(requestPermission),
            "now": .number(Date().timeIntervalSince1970),
        ]
    }

    var hasLaneWork: Bool {
        work != nil || !observerWork.isEmpty
    }

    var isBusy: Bool {
        runtimeRecovery == .opening || hasLaneWork || view?.busy == true
    }

    var status: String {
        progress.value ?? view?.status ?? "写真ライブラリを接続してください。"
    }

    var canTransfer: Bool {
        view?.canTransfer == true && !hasLaneWork
    }

    func configure(address: String, apiKey: String, allowHTTP: Bool, adding: Bool = false) {
        immichArchive.revokeForConnectionChange()
        immichLocked.close()
        let id = UUID().uuidString
        let now = Date().timeIntervalSince1970
        if adding {
            do {
                try send([
                    "type": .string("addImmichConnection"),
                    "settings": .from(ConnectionSettings(address: address, allowHTTP: allowHTTP, credentialID: id)),
                    "key": .string(apiKey),
                    "now": .number(now),
                ])
            } catch { errorMessage = error.localizedDescription }
        } else {
            send([
                "type": .string("configure"),
                "address": .string(address),
                "key": .string(apiKey),
                "allowHTTP": .bool(allowHTTP),
                "id": .string(id),
                "now": .number(now),
            ])
        }
        showSettings = false
    }

    func changeImmichConnection(_ type: String, scope: String? = nil) {
        immichArchive.revokeForConnectionChange()
        immichLocked.close()
        var event: [String: JSONValue] = ["type": .string(type)]
        if let scope {
            event["scope"] = .string(scope)
        }
        send(event)
    }

    func disconnect() {
        changeImmichConnection("disconnect")
    }

    func indexOriginals() {
        send(["type": .string("index"), "id": .string(UUID().uuidString)])
    }

    func completeMove(_ receipt: TransferReceipt) {
        send(["type": .string("completeMove"), "id": .string(receipt.id), "workspace": .string(UUID().uuidString)])
    }

    func stop() {
        deferredRefreshes.observer = false
        deferredRefreshes.observerAlbums = false
        work?.cancel()
        for task in observerWork {
            task.cancel()
        }
    }

    func resumeDeferredWork() {
        guard runtimeRecovery == .idle, !hasLaneWork else { return }
        if pendingInitialization {
            pendingInitialization = false
            deferredRefreshes.library = true
            send(["type": .string("initialize"), "scope": .string(UUID().uuidString)])
        } else if !pendingConnectionEvents.isEmpty {
            resumeAmazonConnection()
        } else if deferredRefreshes.observer || (deferredRefreshes.library && libraryReady) {
            if deferredRefreshes.observer, albumsRequested {
                deferredRefreshes.observerAlbums = true
            }
            deferredRefreshes.observer = false
            deferredRefreshes.library = false
            refresh(preservingError: true)
        } else if deferredRefreshes.albums || deferredRefreshes.observerAlbums, libraryReady {
            deferredRefreshes.albums = false
            deferredRefreshes.observerAlbums = false
            refreshAlbums()
        } else if deferredRefreshes.trash, libraryReady {
            deferredRefreshes.trash = false
            refreshTrash()
        }
    }

    func moveBlockers(_ receipt: TransferReceipt) -> [String] {
        view?.moveBlockers[receipt.id] ?? ["記録を確認できません"]
    }
}
