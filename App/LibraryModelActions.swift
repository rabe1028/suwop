import Foundation
import Photos
import SuwopShell

struct LibraryDeferredRefreshes {
    var library = false
    var history = false
    var observer = false
    var fullNotice = false
    var observerAlbums = false
    var albums = false
    var quietAlbums = false
    var missedAlbums = false
    var trash = false
    var afterTrash = false
    var verifyingFullNotice = false

    mutating func observeAccess(sameFull: Bool, historyEnabled: Bool) {
        fullNotice = sameFull && !historyEnabled
        if !sameFull {
            verifyingFullNotice = false
        }
    }
}

extension LibraryModel {
    /// Navigation events have no native IO and must overtake a held workflow.
    /// Their own short queue preserves leave/reopen order without waiting for it.
    func queueOrganizationNavigation(_ event: [String: JSONValue]) {
        guard runtimeRecovery == .idle, let runtime else { return }
        let previous = organizationNavigationWork
        organizationNavigationWork = Task {
            await previous?.value
            do {
                try Task.checkCancellation()
                let requests = try await runtime.update(.object(event))
                try await publish(runtime.snapshot())
                if !requests.isEmpty {
                    try await resolveRequests(requests, context: shell?.beginWorkflow())
                }
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.userFacingMessage
                }
            }
        }
    }

    func select(_ tile: PhotoTile, selected: Bool) {
        select([tile], selected: selected)
    }

    func select(_ tiles: [PhotoTile], selected: Bool) {
        let ids = tiles.map { JSONValue.number(Double($0.id)) }
        let limit = 512
        for start in stride(from: 0, to: ids.count, by: limit) {
            queueGallerySelection([
                "type": .string("changeSelection"),
                "change": .object([
                    "type": .string("select"),
                    "ids": .array(Array(ids[start...].prefix(limit))),
                    "selected": .bool(selected),
                ]),
            ])
        }
    }

    func selectAll(in window: PhotoWindow) {
        guard let seq = window.layout?.seq else { return }
        do {
            try queueGallerySelection([
                "type": .string("changeSelection"),
                "change": .object([
                    "type": .string("selectAll"), "spec": .from(window.spec), "seq": .number(Double(seq)),
                ]),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    func keepSelection(shownBy spec: BrowserOptions) {
        do {
            try queueGallerySelection([
                "type": .string("changeSelection"),
                "change": .object(["type": .string("keepShown"), "spec": .from(spec)]),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    var editClipboard: EditClipboard? {
        view?.editClipboard
    }

    var pendingEditPastes: [PendingEditPaste] {
        history[.editPaste]?.compactMap {
            if case let .editPaste(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    func applySelection(_ type: String, _ parameters: [String: JSONValue] = [:]) {
        var action = parameters
        action["type"] = .string(type)
        let id = makeOperationID()
        action["id"] = .string(id)
        let event: [String: JSONValue] = ["type": .string("applySelection"), "action": .object(action)]
        if type == "hideApple" {
            sendHide(event, id: id)
        } else if type == "trashBoth" {
            sendBothTrash(event)
        } else if type == "trashImmich" {
            sendImmichTrash(event)
        } else {
            send(event)
        }
    }

    func toggleFavorite(_ tile: PhotoTile) async {
        if let row = await current(tile) {
            favorite(row, value: tile.badges & 1 == 0)
        }
    }

    enum SharedContent {
        case current, currentWithoutLocation, originals
    }

    func share(_ tile: PhotoTile, _ content: SharedContent) async {
        guard let row = await current(tile) else { return }
        switch content {
        case .originals where !row.operationKeys.isEmpty: shareOriginals(row.operationKeys)
        case .originals: break
        case .current, .currentWithoutLocation:
            let source = row.previewChoices.first(where: \.selected)?.key
            shareCurrentImages(from: [source], removeLocation: content == .currentWithoutLocation)
        }
    }

    private func current(_ tile: PhotoTile) async -> SuwopShell.PhotoInfo? {
        guard let query else { return nil }
        let seq = catalogSeq
        do {
            let row = try await query.photoDetail(.init(id: tile.id))
            return !isBusy && self.query === query && seq == catalogSeq ? row : nil
        } catch {
            errorMessage = error.userFacingMessage
            return nil
        }
    }

    func favorite(_ row: SuwopShell.PhotoInfo, value: Bool) {
        guard !row.operationKeys.isEmpty else { return }
        do {
            let keys = Set(row.operationKeys)
            let expectedApple = row.members
                .filter { $0.key.provider == .apple && keys.contains($0.key) }
                .map { AppleFavoriteWitness(isFavorite: $0.isFavorite, key: $0.key, revision: $0.revision) }
            try send([
                "type": .string("setFavorite"),
                "keys": .from(Array(keys)),
                "value": .bool(value),
                "expectedApple": .from(expectedApple),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    func share(_ photos: [UnifiedPhoto]) {
        shareOriginals(Array(Set(photos.flatMap { operationKeys($0) })))
    }

    private func shareOriginals(_ keys: [AssetKey]) {
        do {
            try send([
                "type": .string("share"),
                "keys": .from(keys),
                "id": .string(UUID().uuidString),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    func previewChoices(_ photo: UnifiedPhoto) -> [PreviewChoice] {
        info(photo)?.previewChoices ?? []
    }

    func displayedSource(_ photo: UnifiedPhoto) -> PreviewChoice? {
        previewChoices(photo).first(where: \.selected)
    }

    func previewIdentifier(_ photo: UnifiedPhoto) -> String {
        let source = displayedSource(photo)
        let revision = source.flatMap { shell?.presentationEpoch.revision(for: $0.key) } ?? 0
        return "\(thumbnailGeneration)|\(revision)|\(source?.cacheId ?? "unavailable")"
    }

    var pendingUploads: [PendingUpload] {
        history[.pendingUpload]?.compactMap {
            if case let .pendingUpload(row) = $0.record {
                return row
            }
            return nil
        } ?? []
    }

    var uploadIntents: [UploadIntent] {
        history[.uploadIntent]?.compactMap {
            if case let .uploadIntent(row) = $0.record {
                return row
            }
            return nil
        } ?? []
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
            errorMessage = error.userFacingMessage
        }
    }

    var connection: ConnectionSettings? {
        view?.connection
    }

    var remoteVersion: Version? {
        view?.remoteVersion
    }

    var serverVersion: String? {
        view?.serverVersion
    }

    func operationKeys(_ photo: UnifiedPhoto) -> [AssetKey] {
        info(photo)?.operationKeys ?? []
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
        deferredRefreshes.afterTrash = true
        deferredRefreshes.library = true
    }

    /// Cancelling the confirmation keeps the access, so nothing is read again.
    func refreshAfterImmichTrash() {
        guard let query else { return }
        Task {
            if let info = try? await query.librarySummary(), info.immichAccess != .unavailable {
                return
            }
            refreshAfterAppleTrash()
            resumeDeferredWork()
        }
    }

    func refreshAfterAppleVisibility() {
        deferredRefreshes.library = true
    }

    /// Every photo is dated again, also when other work is running at that moment.
    func refreshAfterTimeZoneChange() {
        deferredRefreshes.library = true
        resumeDeferredWork()
    }

    /// PhotoKit notifications may be delayed during suspension.
    func sceneBecameActive(returningFromBackground: Bool = false) {
        let current = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        if returningFromBackground, started, current == .authorized, current == appleAuthorization {
            photoLibraryChanged(assetsChanged: true, authorization: current)
        } else {
            reconcileAppleAuthorization(current)
        }
        photoObservation?.synchronize(for: current)
    }

    func refresh(requestPermission: Bool = false, preservingError: Bool = false) {
        send(Self.refreshEvent(requestPermission: requestPermission), preservingError: preservingError)
    }

    static func refreshEvent(requestPermission: Bool = false) -> [String: JSONValue] {
        [
            "type": .string("refresh"),
            "permission": .bool(requestPermission),
            "now": .number(Date().timeIntervalSince1970),
            "timeZone": .string(TimeZone.current.identifier),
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

    /// Returns the identifier the saved connection will carry.
    @discardableResult func configure(
        address: String, apiKey: String, allowHTTP: Bool, adding: Bool = false
    ) -> String {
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
            } catch { errorMessage = error.userFacingMessage }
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
        return id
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

    var canConfirmMove: Bool {
        canStartWork && !isBusy
    }

    func completeMove(_ receipt: TransferReceipt) {
        guard canConfirmMove else { return }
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

    /// A clean launch needs no intermediate empty gallery. Check readiness
    /// before joining initialization to the otherwise deferred refresh.
    func beginEvent(_ event: [String: JSONValue], runtime: RustRuntime) async throws -> [EffectRequest] {
        if event["type"]?.string == "initialize" {
            try await browseAsRemembered(runtime)
        }
        let requests = try await runtime.update(.object(event))
        guard event["type"]?.string == "initialize", requests.isEmpty, view == nil,
              deferredRefreshes.library else { return requests }
        let initial = try await runtime.snapshot()
        guard initial.view.libraryReadiness == .ready, initial.view.error == nil,
              observerWork.isEmpty, pendingConnectionEvents.isEmpty, !Task.isCancelled else { return requests }
        deferredRefreshes.library = false
        // Match the automatic refresh after an unavailable initial view.
        // A real authorization change still redacts via photoLibraryChanged.
        preservingDiagnostic = true
        return try await runtime.update(.object(Self.refreshEvent()))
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
            deferredRefreshes.verifyingFullNotice = deferredRefreshes.observer && deferredRefreshes.fullNotice
            deferredRefreshes.fullNotice = false
            deferredRefreshes.observer = false
            deferredRefreshes.library = false
            refresh(preservingError: true)
        } else if deferredRefreshes.albums, libraryReady {
            deferredRefreshes.albums = false
            deferredRefreshes.observerAlbums = false
            refreshAlbums(quietly: deferredRefreshes.quietAlbums)
        } else if deferredRefreshes.observerAlbums, libraryReady {
            deferredRefreshes.observerAlbums = false
            send(
                ["type": .string("appleAlbumsChanged")],
                preservingError: true,
                quietly: deferredRefreshes.quietAlbums
            )
        } else if deferredRefreshes.trash, libraryReady {
            deferredRefreshes.trash = false
            refreshTrash()
        }
    }
}
