import Foundation
import Photos
import SuwopShell
import SwiftUI

@MainActor final class LibraryModel: ObservableObject {
    @Published private(set) var view: ViewModel?
    let progress = LibraryProgress()
    private(set) var presentationIndex: LibraryPresentationIndex?
    private var effectViewVersion: String?
    @Published var errorMessage: String?
    @Published private(set) var runtimeRecovery = LibraryRuntimeRecovery.idle
    @Published private(set) var runtimeSceneEpoch: UInt64 = 0
    @Published var showSettings = false
    @Published var showTransfers = false
    @Published var showTrash = false
    @Published var showAppleTrash = false
    @Published var showAppleVisibility = false
    @Published var showEditPasteRecords = false
    @Published var thumbnailGeneration = UUID()
    private(set) var runtime: RustRuntime?
    private(set) var shell: AppleShell?
    @Published private(set) var semanticSearch: SemanticSearchModel?
    private var executeEffect: (@MainActor (ShellOperation, ContentPresentationContext?) async throws -> JSONValue)?
    private var photoObservation: PhotoObserverRegistration?
    private var appleAuthorization = PhotoObserverRegistration.initialLibraryAuthorization()
    private var appleAuthorizationBarriers: Set<UUID> = []
    @Published private(set) var work: Task<Void, Never>?
    @Published private(set) var observerWork: [Task<Void, Never>] = []
    private var browseWork: Task<Void, Never>?
    private var gallerySelectionWork: Task<Void, Never>?
    var organizationNavigationWork: Task<Void, Never>?
    @Published private(set) var gallerySelectionPending = false
    private var gallerySelectionSequence: UInt64 = 0
    private var previewWork: Task<Void, Never>?
    private var browseGeneration: UInt64 = 0
    private var publishedRevision: UInt64 = 0
    private var timelineSectionCache = TimelineSectionCache()
    private(set) var started = false
    var pendingInitialization = false
    var deferredRefreshes = LibraryDeferredRefreshes()
    var pendingAmazonAccount: String?
    private(set) var albumsRequested = false
    let thumbnails = NSCache<NSString, PlatformImage>()
    let previews = NSCache<NSString, PlatformImage>()
    let thumbnailLoads = ImageLoadQueue(width: 8)
    let previewLoads = ImageLoadQueue(width: 3)
    var thumbnailAnchor: (position: Int, forward: Bool)?
    let protection = ProtectedLibrarySession()
    let immichLocked = ImmichLockedLibrarySession()
    let immichArchive = ImmichArchiveSession()
    let ordinarySelected = OrdinarySelectedImageSession()
    let ordinaryLivePairImages = OrdinaryLivePairImageSession()

    #if SUWOP_VRT
        var beforeAppleChange: (@MainActor () throws -> Void)?
        var beforeGallerySelection: (@MainActor () throws -> Void)?
        var thumbnailEffect: (@MainActor (AssetKey, Bool) async throws -> PlatformImage)?
        private(set) var snapshotImages: [AssetKey: PlatformImage] = [:]
        init(
            runtime: RustRuntime,
            thumbnailEffect: (@MainActor (AssetKey, Bool) async throws -> PlatformImage)? = nil,
            executeEffect: @escaping @MainActor (ShellOperation) async throws -> JSONValue
        ) {
            self.runtime = runtime
            self.executeEffect = { operation, _ in try await executeEffect(operation) }
            self.thumbnailEffect = thumbnailEffect
            started = true
        }

        init(snapshotView: ViewModel, images: [AssetKey: PlatformImage], semanticSearch: SemanticSearchModel? = nil) {
            view = snapshotView
            presentationIndex = LibraryPresentationIndex(view: snapshotView)
            snapshotImages = images
            self.semanticSearch = semanticSearch
            started = true
        }

        convenience init(
            coldStartRuntime runtime: RustRuntime,
            shell: AppleShell,
            initialAppleAuthorization: PHAuthorizationStatus,
            initiallyStarted: Bool,
            executeEffect: @escaping @MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue
        ) {
            self.init(
                runtime: runtime,
                shell: shell,
                initialAppleAuthorization: initialAppleAuthorization,
                executeEffect: executeEffect
            )
            started = initiallyStarted
        }
    #endif

    #if SUWOP_VRT || SUWOP_NATIVE_ACCEPTANCE
        init(
            runtime: RustRuntime,
            shell: AppleShell,
            initialAppleAuthorization: PHAuthorizationStatus = PhotoObserverRegistration.initialLibraryAuthorization(),
            initiallyStarted: Bool = true,
            observeNativePhotoChanges: (@MainActor (Bool) -> Void)? = nil,
            thumbnailEffect: (@MainActor (AssetKey, Bool) async throws -> PlatformImage)? = nil,
            executeEffect: @escaping @MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue
        ) {
            self.runtime = runtime
            self.shell = shell
            appleAuthorization = initialAppleAuthorization
            #if SUWOP_VRT
                self.thumbnailEffect = thumbnailEffect
                protection.executeEffect = executeEffect
                immichLocked.executeEffect = executeEffect
                immichArchive.executeEffect = executeEffect
            #endif
            self.executeEffect = { operation, context in
                guard let context else { throw CancellationError() }
                return try await executeEffect(operation, context)
            }
            started = initiallyStarted
            configurePrivateSessions(runtime: runtime, shell: shell)
            if let observeNativePhotoChanges {
                installEffectExecutor(executeEffect)
                photoObservation = PhotoObserverRegistration(model: self, recordChange: observeNativePhotoChanges)
            }
        }

    #endif

    init() {
        #if DEBUG
            // Hosted acceptance owns its shell. Do not concurrently
            // start the normal UI workflow against the user's canonical store.
            let hosted = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
            if hosted || ProcessInfo.processInfo.environment["SUWOP_AMAZON_LIVE"] == "1" {
                return
            }
        #endif
        do {
            runtime = try RustRuntime { [weak self] revision, error in
                Task { @MainActor in await self?.recoverRuntime(after: revision, error: error) }
            }
            let nativeShell = try AppleShell()
            shell = nativeShell
            semanticSearch = .connected(to: nativeShell, library: self)
            installEffectExecutor { operation, context in
                try await nativeShell.execute(operation, context: context)
            }
        } catch { errorMessage = error.localizedDescription }
        if let runtime, let shell {
            configurePrivateSessions(runtime: runtime, shell: shell)
            photoObservation = PhotoObserverRegistration(model: self)
        }
        configureImageCaches()
    }

    /// PhotoKit notifications may be delayed while the app is suspended. Check
    /// permission before foreground interaction can reuse an earlier presentation.
    func sceneBecameActive() {
        let current = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        reconcileAppleAuthorization(current)
        photoObservation?.synchronize(for: current)
    }

    /// The value is supplied separately so acceptance can exercise transitions
    /// without changing the host or the user's Photos authorization.
    func reconcileAppleAuthorization(_ current: PHAuthorizationStatus) {
        guard started else {
            // The initial scene callback can precede .task/start(). No content
            // has been published; initialize must load persistence before scan.
            appleAuthorization = current
            return
        }
        // Limited membership can change while suspended without changing this
        // enum or delivering PHChange before foreground interaction resumes.
        guard current == .limited || current != appleAuthorization || !appleAuthorizationBarriers.isEmpty
        else { return }
        photoLibraryChanged(assetsChanged: true, authorization: current)
    }

    /// The production PhotoObserver callback path, shared with ordering regressions.
    func photoLibraryChanged(
        assetsChanged: Bool, authorization: PHAuthorizationStatus = PHPhotoLibrary.authorizationStatus(for: .readWrite)
    ) {
        appleAuthorization = authorization
        guard assetsChanged else {
            if albumsRequested {
                refreshAlbums()
            }
            return
        }
        // Limited membership may change without an authorization enum change.
        // Suspend every asset notification, including the foreground handoff.
        if let token = shell?.presentationEpoch.suspendContentAdmission() {
            appleAuthorizationBarriers.insert(token)
        }
        if protection.ownerSceneID != nil {
            protection.close()
        }
        shell?.invalidateContentPresentations()
        invalidateThumbnails()
        redactErrorAfterAccessChange()
        notifyPhotoChange()
    }

    func refreshAlbums(preservingError: Bool = true) {
        albumsRequested = true
        if isBusy {
            deferredRefreshes.albums = true
        } else {
            send(["type": .string("refreshAlbums")], preservingError: preservingError)
        }
    }

    func browse(query: String, filter: PhotoFilter, sort: PhotoSort, presence: Presence?, provider: Provider? = nil) {
        guard runtimeRecovery == .idle, let runtime else { return }
        browseWork?.cancel()
        browseGeneration &+= 1
        let generation = browseGeneration
        browseWork = Task {
            do {
                let snapshot = try await runtime.browse(BrowserOptions(
                    filter: filter,
                    presence: presence,
                    provider: provider,
                    query: query,
                    sort: sort,
                    timeZone: TimeZone.current.identifier
                ))
                guard !Task.isCancelled, generation == browseGeneration else { return }
                publish(snapshot)
            } catch {
                if !Task.isCancelled, generation == browseGeneration {
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    func selectGalleryPhotos(_ photoIDs: [String], selected: Bool) {
        queueGallerySelection([
            "type": .string("selectGalleryPhotos"),
            "photoIDs": .array(photoIDs.map(JSONValue.string)),
            "selected": .bool(selected),
        ])
    }

    func toggleGalleryPhoto(_ photoID: String) {
        queueGallerySelection(["type": .string("toggleGalleryPhoto"), "photoID": .string(photoID)])
    }

    func clearGallerySelection() {
        queueGallerySelection(["type": .string("clearGallerySelection")])
    }

    /// Selection is ephemeral Core state, not a native operation. Preserve rapid
    /// clicks in order instead of dropping them through the workflow busy guard.
    private func queueGallerySelection(_ event: [String: JSONValue]) {
        guard runtimeRecovery == .idle, let runtime else { return }
        gallerySelectionPending = true
        let previous = gallerySelectionWork
        gallerySelectionSequence &+= 1
        let sequence = gallerySelectionSequence
        gallerySelectionWork = Task {
            await previous?.value
            defer {
                if sequence == gallerySelectionSequence {
                    gallerySelectionWork = nil
                    gallerySelectionPending = false
                }
            }
            do {
                try Task.checkCancellation()
                #if SUWOP_VRT
                    try beforeGallerySelection?()
                #endif
                let requests = try await runtime.update(.object(event))
                try await readView()
                try await resolveRequests(requests, context: shell?.beginWorkflow())
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    /// Navigation events have no native IO and must overtake a held people page.
    /// Their own short queue preserves leave/reopen order without waiting for that page.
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
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    func choosePreview(_ photo: UnifiedPhoto, key: AssetKey, chosen: @escaping @MainActor (AssetKey) -> Void) {
        guard !isBusy, let runtime, let anchor = photo.assets.first?.key else { return }
        previewWork?.cancel()
        errorMessage = nil
        previewWork = Task {
            do {
                let snapshot = try await runtime.choosePreview(anchor: anchor, key: key)
                guard !Task.isCancelled else { return }
                publish(snapshot)
                if !snapshot.view.busy, snapshot.view.error == nil {
                    chosen(key)
                }
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    func start() {
        guard !started else { return }
        started = true
        pendingInitialization = true
        resumeDeferredWork()
    }

    func send(
        _ event: [String: JSONValue],
        preservingError: Bool = false,
        completion: (@MainActor (Bool) -> Void)? = nil
    ) {
        guard runtimeRecovery == .idle, !hasLaneWork, let runtime, executeEffect != nil else {
            completion?(false)
            return
        }
        if !preservingError {
            errorMessage = nil
        }
        // Native observation and Rust generations count different events. Capture
        // the shell context once before runtime.update or the first suspension.
        let presentationContext = shell?.beginWorkflow()
        work = Task {
            defer {
                work = nil
                resumeDeferredWork()
            }
            do {
                let requests = try await runtime.update(.object(event))
                try await readView()
                try await resolveRequests(requests, context: presentationContext)
                completion?(view?.error == nil)
            } catch {
                if !preservingError || errorMessage == nil {
                    errorMessage = error.localizedDescription
                }
                completion?(false)
            }
        }
    }
}

extension LibraryModel {
    func timelineSections(grouping: TimelineGrouping, sort: PhotoSort) -> [TimelineSection] {
        timelineSectionCache.sections(revision: publishedRevision, grouping: grouping, sort: sort, rows: visibleRows) {
            displayedSource($0.photo)?.capturedAt
        }
    }

    private func readView() async throws {
        guard let runtime else { return }
        let version = try await runtime.progress().version // First: a racing change forces another read.
        let span = PerformanceTrace.begin(.snapshot)
        defer { PerformanceTrace.end(span) }
        try await publish(runtime.snapshot())
        effectViewVersion = version
    }

    func publish(_ snapshot: RuntimeSnapshot) {
        guard runtimeRecovery == .idle, snapshot.revision >= publishedRevision else { return }
        PerformanceTrace.recordSnapshot(snapshot)
        let span = PerformanceTrace.begin(.publish)
        defer { PerformanceTrace.end(span) }
        // Best-effort background retirement: keep a copy until every session
        // receives the new snapshot. Other owners may still release on MainActor.
        let retiredView = view
        let retiredIndex = presentationIndex
        defer {
            Task.detached(priority: .utility) {
                withExtendedLifetime((retiredView, retiredIndex)) {}
            }
        }
        publishedRevision = snapshot.revision
        progress.value = nil
        let previousKeys = presentationIndex?.assetKeys ?? []
        let currentKeys = snapshot.presentationIndex.assetKeys
        let removed = !previousKeys.isSubset(of: currentKeys)
        let contentChanged = view != nil && view?.privateContentRevision != snapshot.view.privateContentRevision
        if contentChanged {
            shell?.invalidateProtectedPresentations()
        }
        if removed {
            let removedKeys = previousKeys.subtracting(currentKeys)
            let priorReadOnly =
                Set((view?.ordinarySelectedPresentation.map(\.key) ?? []) +
                    (view?.ordinaryLivePairs.map(\.parentKey) ?? []))
            let priorOperations = presentationIndex?.operationKeys ?? []
            let isolatedProofLoss = !contentChanged &&
                view?.ordinarySelectedGeneration == snapshot.view.ordinarySelectedGeneration &&
                removedKeys.isSubset(of: priorReadOnly) && removedKeys.isDisjoint(with: priorOperations)
            // Read-only proof loss is reconciled exactly below. It cannot revoke
            // a newly issued operation for an independent ordinary source.
            if !isolatedProofLoss {
                shell?.invalidateContentPresentations()
            }
        }
        let pairProofChanged = view?.ordinaryLivePairs.map { "\($0.proofID)|\($0.generation)" } != snapshot.view
            .ordinaryLivePairs.map { "\($0.proofID)|\($0.generation)" }
        let replacedSource = view?.previewSources.contains { id, key in
            snapshot.view.previewSources[id] != key
        } ?? false
        if contentChanged || removed || replacedSource || pairProofChanged {
            invalidateThumbnails()
        }
        redactErrorIfAccessReduced(
            to: snapshot.view,
            replacedSource: replacedSource,
            lostKeys: removed || !(presentationIndex?.operationKeys ?? [])
                .isSubset(of: snapshot.presentationIndex.operationKeys)
        )
        ordinaryLivePairImages.receive(snapshot)
        presentationIndex = snapshot.presentationIndex
        timelineSectionCache = TimelineSectionCache()
        view = snapshot.view
        prefetchAfterPublish()
        protection.receive(snapshot)
        immichLocked.receive(snapshot)
        immichArchive.receive(snapshot)
        ordinarySelected.receive(snapshot)
        shell?.ordinaryLivePairEffects.reconcile(snapshot.view.ordinaryLivePairs)
        if let failure = view?.error, errorMessage == nil {
            errorMessage = failure
        }
    }
}

private extension LibraryModel {
    func installEffectExecutor(
        _ execute: @escaping @MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue
    ) {
        executeEffect = { [weak self] operation, context in
            guard let context else { throw CancellationError() }
            defer {
                if operation.type == "appleScan", let self {
                    self.appleAuthorization = self.photoObservation?
                        .synchronizeAfterScan(previousAuthorization: self.appleAuthorization)
                        ?? self.appleAuthorization
                }
            }
            return try await execute(operation, context)
        }
    }

    func configurePrivateSessions(runtime: RustRuntime, shell: AppleShell) {
        configurePrivateSessions(runtime: runtime, shell: shell) { [weak self] event, context in
            guard let self, runtimeRecovery == .idle else { throw CancellationError() }
            let requests = try await runtime.update(.object(event))
            try await readView()
            try await resolveRequests(requests, context: context)
        }
    }

    func recoverRuntime(after revision: UInt64, error: BridgeRuntimeRetired) async {
        guard runtimeRecovery == .idle, let runtime, let executeEffect else { return }
        runtimeRecovery = .opening
        let previous = observerWork.last ?? work
        stop()
        deferredRefreshes = LibraryDeferredRefreshes()
        pendingInitialization = false
        retirePresentation(at: revision)
        errorMessage = error.localizedDescription
        releaseAppleBarriers(appleAuthorizationBarriers)

        // An in-flight effect can still finish a durable write after cancellation.
        await previous?.value
        let context = shell?.beginWorkflow()
        work = Task {
            defer {
                work = nil
                resumeDeferredWork()
            }
            do {
                let snapshot = try await runtime.reopen(
                    scope: UUID().uuidString,
                    execute: { try await executeEffect($0, context) },
                    reconnect: { @MainActor in
                        let requests = try await runtime.update(.object(Self.refreshEvent()))
                        try await self.resolveRequests(requests, context: context, publishing: false)
                    }
                )
                started = true
                pendingInitialization = false
                runtimeRecovery = .idle
                resumeSessionCommands()
                if appleAuthorizationBarriers.isEmpty {
                    publish(snapshot)
                } else {
                    notifyPhotoChange()
                }
                runtimeSceneEpoch &+= 1
                errorMessage = error.localizedDescription
            } catch {
                runtimeRecovery = .unavailable
                errorMessage = "写真ライブラリの操作を中止しました。再起動できなかったため、アプリを開き直してください。"
            }
        }
    }

    func retirePresentation(at revision: UInt64) {
        browseWork?.cancel()
        gallerySelectionWork?.cancel()
        organizationNavigationWork?.cancel()
        previewWork?.cancel()
        publishedRevision = max(publishedRevision, revision)
        view = nil
        presentationIndex = nil
        progress.value = nil
        effectViewVersion = nil
        timelineSectionCache = TimelineSectionCache()
        retireSessionPresentations(at: revision)
    }

    func releaseAppleBarriers(_ barriers: Set<UUID>) {
        for token in barriers {
            shell?.presentationEpoch.resumeContentAdmission(token)
            appleAuthorizationBarriers.remove(token)
        }
    }

    func resolveRequests(
        _ initial: [EffectRequest], context: ContentPresentationContext?, publishing: Bool = true
    ) async throws {
        guard let runtime, let executeEffect else { throw SuwopError("入出力が利用できません。") }
        try await EffectBatch.drainRuntime(initial, runtime: runtime, context: context, execute: executeEffect) {
            guard publishing else { return }
            let current = try await runtime.progress()
            self.progress.value = current.progress
            if self.effectViewVersion != current.version {
                try await self.readView()
            }
        }
        guard publishing else { return }
        guard try await runtime.progress().version == effectViewVersion else { return try await readView() }
        progress.value = nil // Count-only progress keeps the version; clear it as publish would.
    }

    private func notifyPhotoChange() {
        guard runtimeRecovery == .idle, let runtime, executeEffect != nil else { return }
        let previous = observerWork.last ?? work
        let barriers = appleAuthorizationBarriers
        let notificationContext = shell?.beginWorkflow()
        observerWork.append(Task {
            defer {
                observerWork.removeFirst()
                resumeDeferredWork()
            }
            do {
                #if SUWOP_VRT
                    try beforeAppleChange?()
                #endif
                let requests = try await runtime.update(.object(["type": .string("appleChanged")]))
                // Reopen native admission only after Rust revoked old catalog
                // authority. New reads still require the subsequent fresh scan.
                releaseAppleBarriers(barriers)
                let context = barriers.isEmpty ? notificationContext : shell?.beginWorkflow()
                // Rust revocation cannot wait for work. Issued cleanup cannot be dropped on stop.
                await previous?.value
                try await readView()
                try await resolveRequests(requests, context: context)
                if started, !Task.isCancelled {
                    deferredRefreshes.observer = true
                }
            } catch {
                if errorMessage == nil {
                    errorMessage = error.localizedDescription
                }
                await previous?.value
            }
        })
    }
}
