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
    private var publishedPresentation: LibraryPresentationRevision?
    private var timelineSectionCache = TimelineSectionCache()
    private(set) var started = false
    var pendingInitialization = false
    var deferredRefreshes = LibraryDeferredRefreshes()
    var pendingConnectionEvents: [[String: JSONValue]] = []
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

    var beforeAppleChange: (@MainActor () throws -> Void)?
    var beforeGallerySelection: (@MainActor () throws -> Void)?
    var fetchThumbnail: @MainActor (LibraryModel, AssetKey, Bool) async throws -> PlatformImage = loadShellThumbnail
    var validateImageRevision: @MainActor (LibraryModel, AssetKey, ContentPresentationContext?, String?) async throws
        -> String? = validateShellImageRevision
    var cachedImage: @MainActor (AssetKey, NSString, NSCache<NSString, PlatformImage>) -> PlatformImage? = cachedRaster

    private var previousPresentation: @MainActor (LibraryModel) throws -> LibraryPresentationRevision? = {
        $0.publishedPresentation
    }

    #if SUWOP_VRT
        init(
            runtime: RustRuntime,
            thumbnailEffect: (@MainActor (AssetKey, Bool) async throws -> PlatformImage)? = nil,
            executeEffect: @escaping @MainActor (ShellOperation) async throws -> JSONValue
        ) {
            self.runtime = runtime
            self.executeEffect = { operation, _ in try await executeEffect(operation) }
            if let thumbnailEffect {
                fetchThumbnail = { _, key, preview in try await thumbnailEffect(key, preview) }
            }
            validateImageRevision = { _, key, _, revision in
                try await runtime.ordinaryContentRevision(
                    keys: [key], expectedRevision: revision, requiresPublishedKey: true
                )
            }
            started = true
        }

        init(snapshotView: ViewModel, images: [AssetKey: PlatformImage], semanticSearch: SemanticSearchModel? = nil) {
            view = snapshotView
            presentationIndex = LibraryPresentationIndex(view: snapshotView)
            cachedImage = { key, id, cache in images[key] ?? cache.object(forKey: id) }
            validateImageRevision = { model, key, _, _ in
                guard images[key] != nil else { throw CancellationError() }
                return model.view?.privateContentRevision
            }
            previousPresentation = { model in
                try model.publishedPresentation ?? model.view.map { try LibraryPresentationRevision(fixture: $0) }
            }
            self.semanticSearch = semanticSearch
            started = true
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
            sessionExecuteEffect: (@MainActor (ShellOperation, ContentPresentationContext) async throws
                -> JSONValue)? = nil,
            executeEffect: @escaping @MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue
        ) {
            self.runtime = runtime
            self.shell = shell
            appleAuthorization = initialAppleAuthorization
            if let thumbnailEffect {
                fetchThumbnail = { _, key, preview in try await thumbnailEffect(key, preview) }
            }
            let sessionExecute = sessionExecuteEffect ?? executeEffect
            let sessionExecutor: AppleShell.SessionExecutor = { _, operation, context in
                try await sessionExecute(operation, context)
            }
            protection.executeEffect = sessionExecutor
            immichLocked.executeEffect = sessionExecutor
            immichArchive.executeEffect = sessionExecutor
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
        } catch { errorMessage = error.userFacingMessage }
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

    func browse(_ options: BrowserOptions) {
        guard runtimeRecovery == .idle, let runtime else { return }
        browseWork?.cancel()
        browseGeneration &+= 1
        let generation = browseGeneration
        browseWork = Task {
            do {
                let snapshot = try await runtime.browse(options)
                guard !Task.isCancelled, generation == browseGeneration else { return }
                publish(snapshot)
            } catch {
                if !Task.isCancelled, generation == browseGeneration {
                    errorMessage = error.userFacingMessage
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
                try beforeGallerySelection?()
                let requests = try await runtime.update(.object(event))
                try await readView()
                try await resolveRequests(requests, context: shell?.beginWorkflow())
            } catch {
                if !Task.isCancelled {
                    errorMessage = error.userFacingMessage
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
                try await publish(runtime.presentationSnapshot())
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
                    errorMessage = error.userFacingMessage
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

    var canStartWork: Bool {
        runtimeRecovery == .idle && !hasLaneWork && runtime != nil && executeEffect != nil
    }

    func send(
        _ event: [String: JSONValue],
        preservingError: Bool = false,
        completion: (@MainActor (Bool) -> Void)? = nil
    ) {
        guard canStartWork, let runtime else {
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
                    errorMessage = error.userFacingMessage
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
        try await publish(runtime.presentationSnapshot())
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
        let retiredPresentation = publishedPresentation
        defer {
            Task.detached(priority: .utility) {
                withExtendedLifetime((retiredView, retiredIndex, retiredPresentation)) {}
            }
        }
        publishedRevision = snapshot.revision
        shell?.presentationEpoch.independentProviders = Set(snapshot.view.contentChangeIndependentProviders)
        progress.value = nil
        applyInvalidations(from: snapshot.presentationRevision)
        publishedPresentation = snapshot.presentationRevision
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

    private func applyInvalidations(from current: LibraryPresentationRevision?) {
        do {
            guard let current else { throw CancellationError() }
            let changes = try current.invalidations(since: previousPresentation(self))
            if changes.protectedContent {
                shell?.invalidateProtectedPresentations()
            }
            if changes.ordinaryContent {
                shell?.invalidateContentPresentations()
            }
            if changes.thumbnails {
                invalidateThumbnails()
            }
            if changes.redactError {
                redactErrorAfterAccessChange()
            }
        } catch {
            shell?.invalidateProtectedPresentations()
            shell?.invalidateContentPresentations()
            invalidateThumbnails()
            redactErrorAfterAccessChange()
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
        errorMessage = error.userFacingMessage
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
                errorMessage = error.userFacingMessage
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
        publishedPresentation = nil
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
                try beforeAppleChange?()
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
                    errorMessage = error.userFacingMessage
                }
                await previous?.value
            }
        })
    }
}
