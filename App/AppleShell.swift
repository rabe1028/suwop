import Foundation
import SuwopShell

@MainActor final class AppleShell {
    let root: URL
    var runtime: RustRuntime?
    let importStaging: ExternalImportStaging
    let localStore: LocalStore
    let operationWorkspaces: OperationWorkspaces
    #if os(macOS)
        var hintLibrary: URL?
    #endif
    private let workspaceParent: URL
    var catalogChanged: (@MainActor () -> Void)?
    private(set) var apple: ApplePhotosStore?
    let http = HTTPExecutor()
    #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
        var providerFixtureThumbnailCredential: (@MainActor (ConnectionSettings) throws -> String)?
    #endif
    let ordinaryContent = OrdinaryContentAccess()
    let immichThumbnailIdentity = ImmichThumbnailIdentityCache()
    let ordinaryLivePairEffects = OrdinaryLivePairEffects()
    let ordinaryLivePairImages = OrdinaryLivePairImageAccess()
    let ordinarySelectedAccess = OrdinarySelectedNativeAccess()
    var ordinarySelectedInvalidated: (@MainActor () -> Void)?
    let archiveAccess = ImmichArchiveNativeAccess()
    let archiveConfirmation = ImmichArchiveConfirmation()
    private let sharing = SystemSharing()
    let playback = SystemPlayback()
    private let imageEditing = SystemImageEditing()
    private let photoEditing = ApplePhotoEditing()
    private let confirmation = SystemConfirmation()
    let visibilityConfirmation = ImmichVisibilityConfirmation()
    let livePlacementConfirmation = ImmichLivePlacementConfirmation()
    let liveKeepConfirmation = ImmichLiveKeepConfirmation()
    var liveKeepConfirmationCurrent: (@MainActor (LiveKeepPrompt) async throws -> Bool)?
    let privateMediaBatchScope = PrivateMediaConsumerRegistry.BatchWriteScope()
    var livePlacementConfirmationCurrent: (@MainActor (LivePlacementPrompt) async throws -> Bool)?
    let photoReversion = ApplePhotoReversion()
    let presentationEpoch = ContentPresentationEpoch()
    let protectedAccess = ProtectedNativeAccess()
    let immichLockedAccess: ImmichLockedNativeAccess
    let immichLockedVideoAccess: ImmichLockedVideoNativeAccess
    let immichLockedLiveAccess = ImmichLockedLiveNativeAccess()
    let amazonHTTP = AmazonHTTP()
    let amazonSubmission = NativeSubmissionGate()
    let privateMediaCaptureScope = PrivateMediaConsumerRegistry.SelectedWriteScope()
    var immichVisibilityConfirmationCurrent: (@MainActor (ImmichVisibilityPrompt) async throws -> Bool)?
    var immichLockedTimerEffect: (@MainActor (ImmichLockedTimer) -> Void)?
    lazy var httpTransport: @MainActor (HttpRequest, NativeSubmissionPermit?) async throws -> HttpResponse =
        http.execute
    lazy var presentArchiveConfirmation: @MainActor (ImmichArchivePrompt, ContentPresentationContext) async throws
        -> Bool = archiveConfirmation.present
    lazy var presentVisibilityConfirmation: @MainActor (ImmichVisibilityPrompt, ContentPresentationContext) async throws
        -> Bool = visibilityConfirmation.present
    typealias PhotoInspection = @MainActor (StoredAsset, Bool) async throws -> JSONValue
    lazy var inspectPhoto: PhotoInspection = { [photoEditing, photoReversion] asset, edits in
        if edits {
            return try await .from(photoEditing.readBack(asset))
        }
        return try .from(photoReversion.inspect(asset))
    }

    var appleFallback: (@MainActor () -> Void)?
    let appleNotices = AppleNoticeDeadline()

    func retireUnverifiedApple() {
        presentationEpoch.retireApple()
        imageEditing.invalidateForContentChange(appleOnly: true)
        playback.invalidateForContentChange(appleOnly: true)
        confirmation.invalidateForContentChange(appleOnly: true)
        sharing.invalidateForContentChange(appleOnly: true)
        appleFallback?()
    }

    func invalidateApplePresentations(_ keys: Set<AssetKey>) {
        guard !keys.isEmpty else { return }
        presentationEpoch.invalidateApple(keys)
        imageEditing.invalidateForContentChange(keys)
        playback.invalidateForContentChange(keys)
        confirmation.invalidateForContentChange(keys)
        sharing.invalidateForContentChange(keys)
    }

    func invalidateContentPresentations() {
        immichThumbnailIdentity.invalidate()
        ordinaryLivePairImages.invalidate()
        amazonSubmission.invalidate()
        ordinarySelectedAccess.invalidate()
        ordinarySelectedInvalidated?()
        immichLockedVideoAccess.invalidate()
        immichLockedLiveAccess.invalidate()
        presentationEpoch.invalidate()
        imageEditing.invalidateForContentChange()
        playback.invalidateForContentChange()
        confirmation.invalidateForContentChange()
        visibilityConfirmation.invalidate()
        livePlacementConfirmation.invalidate()
        liveKeepConfirmation.invalidate()
        archiveConfirmation.invalidate()
        sharing.invalidateForContentChange()
    }

    func invalidateImmichLockedPresentations() {
        amazonSubmission.invalidate()
        immichLockedAccess.deactivate()
        immichLockedVideoAccess.invalidate()
        immichLockedLiveAccess.invalidate()
        confirmation.invalidateForContentChange()
        visibilityConfirmation.invalidate()
        livePlacementConfirmation.invalidate()
        liveKeepConfirmation.invalidate()
    }

    func invalidateProtectedPresentations() {
        ordinaryLivePairImages.invalidate()
        amazonSubmission.invalidate()
        ordinarySelectedAccess.invalidate()
        ordinarySelectedInvalidated?()
        immichLockedVideoAccess.invalidate()
        immichLockedLiveAccess.invalidate()
        presentationEpoch.invalidateProtection()
        imageEditing.invalidateForProtection()
        playback.invalidateForProtection()
        confirmation.invalidateForContentChange()
        visibilityConfirmation.invalidate()
        livePlacementConfirmation.invalidate()
        liveKeepConfirmation.invalidate()
        archiveConfirmation.invalidate()
        sharing.invalidateForProtection()
    }

    init(
        root overrideRoot: URL? = nil,
        workspaceParent: URL = FileManager.default.temporaryDirectory,
        immichLockedAccess: ImmichLockedNativeAccess = ImmichLockedNativeAccess(),
        immichLockedVideoAccess: ImmichLockedVideoNativeAccess = ImmichLockedVideoNativeAccess(),
        operationWorkspaces: OperationWorkspaces? = nil
    ) throws {
        self.workspaceParent = workspaceParent
        self.immichLockedAccess = immichLockedAccess
        self.immichLockedVideoAccess = immichLockedVideoAccess
        root = try overrideRoot ?? FileManager.default.url(
            for: .applicationSupportDirectory,
            in: .userDomainMask,
            appropriateFor: nil,
            create: true
        ).appendingPathComponent(
            "Suwop",
            isDirectory: true
        )
        importStaging = ExternalImportStaging(root: root)
        self.operationWorkspaces = try operationWorkspaces ?? OperationWorkspaces()
        localStore = try LocalStore(root: root)
        try FileManager.default.createDirectory(
            at: root,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
    }

    typealias SessionExecutor = @MainActor (AppleShell, ShellOperation, ContentPresentationContext) async throws
        -> JSONValue

    static func executeSessionEffect(
        _ shell: AppleShell, _ operation: ShellOperation, _ context: ContentPresentationContext
    ) async throws -> JSONValue {
        try await shell.execute(operation, context: context)
    }

    // swiftlint:disable:next cyclomatic_complexity - Keep dispatch exhaustive without fallback families.
    func execute(_ operation: ShellOperation, context: ContentPresentationContext) async throws -> JSONValue {
        let route = operation.kind?.appleShellRoute
        if route != .transferDeletion, route != .amazonUpload {
            try context.requireOwner(presentationEpoch)
            try operation.checkCancellation()
        }
        guard let route else { throw SuwopError("未知の入出力要求です。") }
        let data = operation.data ?? .null
        switch route {
        case .transferDeletion:
            return try await transferDeletion(data, context: context)
        case .amazonUpload:
            // Makes the same owner/cancellation checks, reporting them as unsent.
            return try await amazonUpload(data, context: context)
        case .randomId:
            return .string(UUID().uuidString)
        case .wait:
            let milliseconds = try data["milliseconds"].decode(UInt32.self)
            try await Task.sleep(nanoseconds: UInt64(milliseconds) * 1_000_000)
            return .null
        case .confirmUploadResume:
            return try await .from(confirmation.resumeUpload(
                data["prompt"].decode(UploadResumePrompt.self),
                context: context
            ))
        case .confirmTrash:
            return try await .from(confirmation.changeTrash(data["prompt"].decode(TrashPrompt.self), context: context))
        case .confirmForgetUpload:
            return try await .from(confirmation.forgetUpload(
                data["prompt"].decode(UploadForgetPrompt.self),
                context: context
            ))
        case .confirmForgetUploadIntent:
            return try await .from(confirmation
                .forgetUploadIntent(data["prompt"].decode(UploadIntentForgetPrompt.self), context: context))
        case .inspectCurrentImage:
            return try .from(CurrentImageInspector.facts(requiredString(data, "path")))
        case .inspectImageEncoding:
            return try await .from(CurrentImageRendering.inspect(requiredString(data, "path")))
        case .renderCurrentImage:
            return try await .from(CurrentImageRendering.render(
                requiredString(data, "path"),
                plan: data["plan"].decode(CurrentImageRenderPlan.self),
                destination: requiredString(data, "destination")
            ))
        case .readCredential:
            let account = try requiredString(data, "account")
            return try await .string(NativeKeychainRead.run { try Credentials.read(account) })
        case let .amazon(type): return try await amazonEffect(type, data: data, context: context)
        case let .livePair(type): return try await livePairEffect(type, data: data, context: context)
        case let .appleJournal(type): return try await appleJournalEffect(type, data: data, context: context)
        case let .protectedPhotos(type): return try await protectedEffect(type, data: data)
        case let .immichLocked(type): return try await immichLockedEffect(
                type,
                data: data,
                receivedAt: operation.receipt
            )
        case let .stagedImage(type): return try await stagedImageEffect(type, data: data, context: context)
        case let .credential(type): return try credentialEffect(type, data: data)
        case let .externalImport(type): return try await importEffect(type, data: data, context: context)
        case let .file(type): return try await fileEffect(type, data: data, context: context)
        case let .photo(type): return try await photoEffect(type, data: data, context: context)
        case let .album(type): return try await albumEffect(type, data: data, context: context)
        case .appleHint: return try await appleHint(data, context: context, receipt: operation.receipt)
        case .hashFile: return try await .from(ApplePhotosStore.hash(URL(fileURLWithPath: requiredString(
                data,
                "path"
            ))))
        case .http: return try await authorizedHTTP(
                data.decode(HttpRequest.self), context: context, receivedAt: operation.receipt
            )
        case let .editing(type): return try await editingEffect(
                type,
                data: data,
                context: context
            )
        }
    }
}

extension AppleShell {
    private func editingEffect(
        _ type: AppleShellRoute.Editing,
        data: JSONValue,
        context: ContentPresentationContext
    ) async throws -> JSONValue {
        switch type {
        case .appleEditOpen:
            return try await .from(photoEditing.open(
                data["asset"].decode(StoredAsset.self),
                directory: requiredString(data, "directory")
            ))
        case .appleEditSave:
            return try await .from(photoEditing.save(
                requiredString(data, "token"),
                expected: data["asset"].decode(StoredAsset.self),
                plan: data["plan"].decode(ImageRenderPlan.self)
            ))
        case .appleEditClose:
            try photoEditing.close(requiredString(data, "token"))
            return .null
        case .editImage:
            _ = try await ordinaryContent.validate(keys: [data["key"].decode(AssetKey.self)], context: context)
            return try await .from(imageEditing.present(
                data["presentation"].decode(ImageEditPresentation.self),
                sourceKey: data["key"].decode(AssetKey.self),
                context: context
            ))
        case .appleReversionInspect, .appleEditInspect:
            return try await inspectEditing(edits: type == .appleEditInspect, data: data, context: context)
        case .appleRevert:
            let asset = try data["asset"].decode(StoredAsset.self)
            let directory = try URL(fileURLWithPath: requiredString(data, "directory"))
            _ = try await ordinaryContent.validate(keys: [asset.key], context: context)
            let permit = try NativeMutationSubmission.permit(
                context: context, owner: presentationEpoch, gate: amazonSubmission
            )
            return try await .from(photoReversion.revert(asset, to: directory, context: context, permit: permit))
        case .confirmReversion:
            return try await .from(confirmation.revertImage(
                data["prompt"].decode(ReversionPrompt.self),
                context: context
            ))
        case .confirmPasteEdits:
            return try await .from(confirmation.pasteEdits(
                data["prompt"].decode(PasteEditsPrompt.self),
                context: context
            ))
        }
    }

    private func inspectEditing(
        edits: Bool, data: JSONValue, context: ContentPresentationContext
    ) async throws -> JSONValue {
        let asset = try data["asset"].decode(StoredAsset.self)
        try context.requireCurrent(sourceKeys: [asset.key])
        let result = try await inspectPhoto(asset, edits)
        try context.requireCurrent(sourceKeys: [asset.key])
        return result
    }

    private func fileEffect(
        _ type: AppleShellRoute.File, data: JSONValue, context: ContentPresentationContext
    ) async throws -> JSONValue {
        switch type {
        case .copyFile:
            let source = try URL(fileURLWithPath: requiredString(data, "source"))
            let destination = try URL(fileURLWithPath: requiredString(data, "destination"))
            try await NativeFileCopy.copy(from: source, to: destination)
            return .null
        case .shareFiles:
            let request = try data.decode(SharePresentation.self)
            _ = try await ordinaryContent.validate(keys: request.sourceKeys ?? [], context: context)
            return try await .bool(sharing.present(request, context: context))
        case .playMedia:
            let plan = try data["plan"].decode(PlaybackPlan.self)
            _ = try await ordinaryContent.validate(keys: plan.sourceKeys, context: context)
            try await playback.present(plan, context: context)
            return .null
        case .sharingWorkspace:
            return try .string(operationWorkspaces.create(id: requiredString(data, "id")))
        case .workspace:
            let id = try requiredString(data, "id")
            guard UUID(uuidString: id) != nil else { throw SuwopError("作業領域 ID が不正です。") }
            let url = workspaceParent.standardizedFileURL.resolvingSymlinksInPath()
                .appendingPathComponent("suwop-\(id)", isDirectory: true)
            try FileManager.default.createDirectory(
                at: url,
                withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700]
            )
            return .string(url.path)
        case .cleanup:
            let path = try requiredString(data, "path")
            if operationWorkspaces.contains(path: path) {
                try operationWorkspaces.remove(path: path)
            } else {
                try FileManager.default.removeItem(atPath: path)
            }
            return .null
        }
    }
}

private extension AppleShell {
    func credentialEffect(_ type: AppleShellRoute.Credential, data: JSONValue) throws -> JSONValue {
        switch type {
        case .saveCredential:
            try Credentials.save(requiredString(data, "key"), account: requiredString(data, "account"))
            return .null
        case .removeCredential: try Credentials.remove(requiredString(data, "account"))
            return .null
        }
    }

    func protectedEffect(_ type: AppleShellRoute.ProtectedPhotos, data: JSONValue) async throws -> JSONValue {
        switch type {
        case .authenticateProtected: try await .from(protectedAccess.authenticate(
                data["challenge"].decode(ProtectedChallenge.self)
            ))
        }
    }

    private func applyAppleTrash(
        _ data: JSONValue, context: ContentPresentationContext
    ) async throws -> JSONValue {
        let assets = try data["assets"].decode([StoredAsset].self)
        guard let first = assets.first else { throw SuwopError("写真を選択してください。") }
        let permit: NativeSubmissionPermit
        do {
            permit = try NativeMutationSubmission.permit(
                context: context,
                owner: presentationEpoch,
                gate: amazonSubmission,
                appleTrashKeys: assets.map(\.key)
            )
        } catch is CancellationError {
            return try .from(AppleTrashResult(applied: false, error: "削除を開始する前に停止しました。"))
        }
        return try await .from(appleStore(scope: first.key.scope).ordinaryTrash(assets, permit: permit))
    }

    func appleJournalEffect(
        _ type: AppleShellRoute.AppleJournal, data: JSONValue, context: ContentPresentationContext
    ) async throws -> JSONValue {
        switch type {
        case .confirmRawSavings:
            try context.requireCurrent()
            #if os(macOS)
                return try confirmRawSavings(data)
            #else
                return .bool(false)
            #endif
        case .appleRawReplacement:
            let source = try data["source"].decode(AssetKey.self)
            let permit = try NativeMutationSubmission.permit(
                context: context, owner: presentationEpoch, gate: amazonSubmission
            )
            return try await appleStore(scope: source.scope).rawReplacement(data, permit: permit)
        case .confirmAppleTrash: return try await .from(confirmation
                .trashApple(data["prompt"].decode(AppleTrashPrompt.self), context: context))
        case .appleTrashApply: return try await applyAppleTrash(data, context: context)
        case .appleTrashInspect: return try .from(appleStore(scope: requiredString(data, "scope"))
                .inspectTrash(data["keys"].decode([AssetKey].self)))
        case .confirmImmichArchive:
            return try await .bool(confirmImmichArchive(
                data["prompt"].decode(ImmichArchivePrompt.self),
                context: context
            ))
        case .confirmImmichVisibility:
            return try await .bool(confirmImmichVisibility(
                data["prompt"].decode(ImmichVisibilityPrompt.self),
                context: context
            ))
        case .confirmAppleVisibility: return try await .from(confirmation
                .changeAppleVisibility(data["prompt"].decode(AppleVisibilityPrompt.self), context: context))
        case .appleVisibilityApply:
            let request = try data["request"].decode(AppleVisibilityApply.self)
            return try await .from(appleStore(scope: request.scope).applyVisibility(request))
        case .appleVisibilityInspect: return try .from(appleStore(scope: requiredString(data, "scope"))
                .inspectVisibility(data["keys"].decode([AssetKey].self)))
        }
    }
}

extension AppleShell {
    func appleStore(scope: String) -> ApplePhotosStore {
        if let apple, apple.scope == scope {
            return apple
        }
        let store = ApplePhotosStore(scope: scope)
        apple = store
        return store
    }

    func embeddingAppleStore(scope: String) -> ApplePhotosStore {
        appleStore(scope: scope)
    }

    func embeddingThumbnail(_ request: HttpRequest) async throws -> Data {
        try await http.thumbnail(request)
    }
}

private extension AppleShell {
    func confirmImmichVisibility(
        _ prompt: ImmichVisibilityPrompt, context: ContentPresentationContext
    ) async throws -> Bool {
        guard context.permits(), try await immichVisibilityConfirmationCurrent?(prompt) == true else { return false }
        let result = try await presentVisibilityConfirmation(prompt, context)
        guard context.permits(), try await immichVisibilityConfirmationCurrent?(prompt) == true else { return false }
        return result
    }
}
