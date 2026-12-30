import Foundation
import Photos
import SuwopShell
import SwiftUI

@MainActor final class LibraryModel: ObservableObject {
    @Published private(set) var view: ShellView?
    let progress = LibraryProgress()
    @Published var query: LibraryQuery?
    @Published var catalogSeq: Int64 = -1
    @Published var gallery: PhotoWindow?
    @Published var libraryBrowse = LibraryBrowse()
    var browseSettings: UserDefaults?
    @Published var selection = SelectionCounts(assets: 0, photos: 0)
    @Published var libraryInfo: LibraryInfo?
    @Published var transferTargets: [TransferTarget] = []
    @Published var history = LibraryHistory()
    var historyRequests: [HistoryFamily: UUID] = [:]
    @Published var details = PhotoDetails()
    var registry = WindowRegistry()
    var refreshReads: Task<Void, Never>?
    var galleryRequest: GalleryLayout?
    var galleryScene: UUID?
    var grouping: Grouping = .all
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
    private(set) var photoObservation: PhotoObserverRegistration?
    private(set) var appleAuthorization = PhotoObserverRegistration.initialLibraryAuthorization()
    private var appleAuthorizationBarriers: Set<UUID> = []
    private var requestingInitialAppleAccess = false
    private var enqueuedHistoryNotice = false
    var appleHistoryEnabled = (try? CoreBridge.utility(29, input: .null).decode(Bool.self)) == true
    let automaticIndex = AutomaticIndex()
    let choice = PhotoChoice()
    var copiesNeedRefresh = false
    @Published private(set) var work: Task<Void, Never>? {
        didSet { automaticIndex.schedule(self) }
    }

    @Published private(set) var observerWork: [Task<Void, Never>] = [] {
        didSet { automaticIndex.schedule(self, afterObservation: true) }
    }

    private var browseWork: Task<Void, Never>?
    private var gallerySelectionWork: Task<Void, Never>?
    var organizationNavigationWork: Task<Void, Never>?
    @Published private(set) var gallerySelectionPending = false
    private var gallerySelectionSequence: UInt64 = 0
    var previewWork: Task<Void, Never>?
    var opening: Task<Void, Never>?
    private var browseGeneration: UInt64 = 0
    var preservingDiagnostic = false
    private var publishedRevision: UInt64 = 0
    private(set) var started = false
    var pendingInitialization = false
    var deferredRefreshes = LibraryDeferredRefreshes()
    var pendingConnectionEvents: [[String: JSONValue]] = []
    var albumsRequested = false
    var failsQuietly = false
    let thumbnails = NSCache<NSString, PlatformImage>()
    let previews = NSCache<NSString, PlatformImage>()
    let thumbnailLoads = ImageLoadQueue(width: 8)
    let embeddedLoads = ImageLoadQueue(width: 2)
    let previewLoads = ImageLoadQueue(width: 3)
    let protection = ProtectedLibrarySession()
    let immichLocked = ImmichLockedLibrarySession()
    let immichArchive = ImmichArchiveSession()
    let ordinarySelected = OrdinarySelectedImageSession()
    let ordinaryLivePairImages = OrdinaryLivePairImageSession()

    var makeOperationID: @MainActor () -> String = { UUID().uuidString }
    var beforeAppleChange: (@MainActor () throws -> Void)?
    var beforeGallerySelection: (@MainActor () throws -> Void)?
    var fetchThumbnail: @MainActor (LibraryModel, AssetKey, Bool, PhotoFraming) async throws
        -> PlatformImage = loadShellThumbnail
    var fetchDetail: @MainActor (LibraryModel, AssetKey) async throws -> PlatformImage = loadShellDetail
    var fetchMotion: MotionSource = readShellMotion
    var validateImageRevision: @MainActor (LibraryModel, AssetKey, ContentPresentationContext?, String?) async throws
        -> String? = validateShellImageRevision
    var cachedImage: @MainActor (AssetKey, NSString, NSCache<NSString, PlatformImage>) -> PlatformImage? = cachedRaster

    #if SUWOP_VRT
        private var fixtureBridge: CoreBridge?

        init(bridge: CoreBridge, snapshotView: ShellView, images: [AssetKey: PlatformImage]) {
            fixtureBridge = bridge
            started = true
            cachedImage = { key, _, _ in images[key] }
            validateImageRevision = { _, _, _, revision in revision }
            fetchThumbnail = { _, key, _, _ in
                guard let image = images[key] else { throw CancellationError() }
                return image
            }
            var snapshot = RuntimeSnapshot(revision: 0, view: snapshotView)
            snapshot.query = bridge.query
            publish(snapshot)
        }

        init(
            runtime: RustRuntime,
            semanticSearch: SemanticSearchModel? = nil,
            thumbnailEffect: (@MainActor (AssetKey, Bool) async throws -> PlatformImage)? = nil,
            executeEffect: @escaping @MainActor (ShellOperation) async throws -> JSONValue
        ) {
            self.runtime = runtime
            self.semanticSearch = semanticSearch
            semanticSearch?.library = self
            self.executeEffect = { operation, _ in try await executeEffect(operation) }
            if let thumbnailEffect {
                fetchThumbnail = { _, key, preview, _ in try await thumbnailEffect(key, preview) }
            }
            validateImageRevision = { _, key, _, revision in
                try await runtime.ordinaryContentRevision(
                    keys: [key], expectedRevision: revision, requiresPublishedKey: true
                )
            }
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
            shell.runtime = runtime
            appleAuthorization = initialAppleAuthorization
            if let thumbnailEffect {
                fetchThumbnail = { _, key, preview, _ in try await thumbnailEffect(key, preview) }
            }
            let sessionExecute = sessionExecuteEffect ?? executeEffect
            let sessionExecutor: AppleShell.SessionExecutor = { _, operation, context in
                try await sessionExecute(operation, context)
            }
            protection.executeEffect = sessionExecutor
            immichLocked.executeEffect = sessionExecutor
            immichArchive.executeEffect = sessionExecutor
            installEffectExecutor(executeEffect)
            started = initiallyStarted
            configurePrivateSessions(runtime: runtime, shell: shell)
            if let observeNativePhotoChanges {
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
            let nativeShell = try AppleShell()
            runtime = try RustRuntime(root: nativeShell.root) { [weak self] revision, error in
                Task { @MainActor in await self?.recoverRuntime(after: revision, error: error) }
            }
            nativeShell.runtime = runtime
            shell = nativeShell
            semanticSearch = .connected(to: nativeShell, library: self)
            rememberBrowsing(in: .standard)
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

    func reconcileAppleAuthorization(_ current: PHAuthorizationStatus) {
        guard started else {
            // Initialize must load persistence before the first scan.
            appleAuthorization = current
            return
        }
        // The initial Full scan can outlive the grant dialog.
        let firstGrant = appleAuthorization == .notDetermined && current == .authorized
        if requestingInitialAppleAccess, firstGrant, appleAuthorizationBarriers.isEmpty {
            appleAuthorization = current
            return
        }
        // Limited membership can change without a PHChange or an authorization transition.
        guard current == .limited || current != appleAuthorization || !appleAuthorizationBarriers.isEmpty
        else { return }
        photoLibraryChanged(assetsChanged: true, authorization: current)
    }

    func photoLibraryChanged(
        assetsChanged: Bool, authorization: PHAuthorizationStatus = PHPhotoLibrary.authorizationStatus(for: .readWrite)
    ) {
        let sameFull = authorization == .authorized && appleAuthorization == .authorized
        appleAuthorization = authorization
        guard assetsChanged else {
            if albumsRequested {
                refreshAlbums(quietly: deferredRefreshes.quietAlbums)
            }
            return
        }
        if sameFull, appleHistoryEnabled, appleAuthorizationBarriers.isEmpty {
            shell?.appleNotices.received { [weak self] in self?.shell?.retireUnverifiedApple() }
            if runtimeRecovery == .opening {
                deferredRefreshes.history = true
                return
            }
            notifyPhotoChange(history: true)
            return
        }
        deferredRefreshes.history = false
        deferredRefreshes.observeAccess(sameFull: sameFull, historyEnabled: appleHistoryEnabled)
        shell?.appleNotices.reset()
        if let token = shell?.presentationEpoch.suspendContentAdmission() {
            appleAuthorizationBarriers.insert(token)
        }
        if protection.ownerSceneID != nil {
            protection.close()
        }
        shell?.invalidateContentPresentations()
        invalidateThumbnails()
        details.withdraw()
        if !sameFull {
            redactErrorAfterAccessChange()
        }
        notifyPhotoChange()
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
}

extension LibraryModel {
    /// Selection is ephemeral Core state, not a native operation. Preserve rapid
    /// clicks in order instead of dropping them through the workflow busy guard.
    func queueGallerySelection(_ event: [String: JSONValue]) {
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
        quietly: Bool = false,
        confirmationSceneID: String? = nil,
        completion: (@MainActor (Bool) -> Void)? = nil
    ) {
        guard canStartWork, let runtime else {
            completion?(false)
            return
        }
        preservingDiagnostic = preservingError && (
            event["type"]?.string != "refresh" || libraryInfo?.appleAccess == .unavailable ||
                deferredRefreshes.afterTrash || deferredRefreshes.verifyingFullNotice
        )
        deferredRefreshes.afterTrash = false
        failsQuietly = quietly
        if !preservingError {
            errorMessage = nil
        }
        let presentationContext = shell?.beginWorkflow(confirmationSceneID: confirmationSceneID)
        work = Task {
            defer {
                preservingDiagnostic = false
                failsQuietly = false
                deferredRefreshes.verifyingFullNotice = false
                work = nil
                resumeDeferredWork()
            }
            do {
                let requests = try await beginEvent(event, runtime: runtime)
                if !requests.isEmpty {
                    try await readView()
                }
                try await resolveRequests(requests, context: presentationContext)
                completion?(view?.error == nil)
            } catch {
                if !quietly, !preservingError || errorMessage == nil {
                    errorMessage = error.userFacingMessage
                }
                completion?(false)
            }
        }
    }
}

extension LibraryModel {
    private func readView() async throws {
        guard let runtime else { return }
        let version = try await runtime.progress().version // First: a racing change forces another read.
        let span = PerformanceTrace.begin(.snapshot)
        defer { PerformanceTrace.end(span) }
        let snapshot = try await runtime.snapshot()
        // The final read may follow the last effect's publication with no
        // intervening event. Keep its in-flight window reads alive.
        let changed = snapshot.revision != publishedRevision || snapshot.catalogSeq != catalogSeq
        if view == nil || changed || snapshot.query !== query || effectViewVersion != version {
            publish(snapshot)
        }
        effectViewVersion = version
    }

    func publish(_ snapshot: RuntimeSnapshot) {
        guard runtimeRecovery == .idle, snapshot.revision >= publishedRevision else { return }
        PerformanceTrace.recordSnapshot(snapshot)
        let span = PerformanceTrace.begin(.publish)
        defer { PerformanceTrace.end(span) }
        publishedRevision = snapshot.revision
        shell?.presentationEpoch.independentProviders = Set(snapshot.view.contentChangeIndependentProviders)
        progress.value = nil
        if view?.privateContentRevision != snapshot.view.privateContentRevision {
            shell?.invalidateContentPresentations()
            invalidateThumbnails()
            if !preservingDiagnostic {
                redactErrorAfterAccessChange()
            }
            details.withdraw()
        }
        if view?.protectedView.generation != snapshot.view.protectedView.generation {
            shell?.invalidateProtectedPresentations()
        }
        ordinaryLivePairImages.receive(snapshot)
        let previousError = view?.error
        view = snapshot.view
        describeAgain()
        updateWindows(snapshot)
        protection.receive(snapshot)
        immichLocked.receive(snapshot)
        immichArchive.receive(snapshot)
        ordinarySelected.receive(snapshot)
        shell?.ordinaryLivePairEffects.reconcile(snapshot.view.ordinaryLivePairs)
        if let failure = view?.error, failure != previousError, errorMessage == nil, !failsQuietly {
            errorMessage = failure
        }
    }
}

private extension LibraryModel {
    func installEffectExecutor(
        _ execute: @escaping @MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue
    ) {
        shell?.appleFallback = { [weak self] in self?.retireAppleDetail() }
        executeEffect = { [weak self] operation, context in
            guard let context else { throw CancellationError() }
            let initial = self?.appleAuthorization == .notDetermined
            if operation.type == "appleScanOpen", initial, case .bool(true)? = operation.data?["permission"] {
                self?.requestingInitialAppleAccess = true
            }
            defer {
                if operation.type == "appleScanOpen", let self {
                    requestingInitialAppleAccess = false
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

    func retirePresentation(at revision: UInt64) {
        browseWork?.cancel()
        gallerySelectionWork?.cancel()
        organizationNavigationWork?.cancel()
        previewWork?.cancel()
        publishedRevision = max(publishedRevision, revision)
        refreshReads?.cancel()
        resetWindows()
        view = nil
        progress.value = nil
        effectViewVersion = nil
        retireSessionPresentations(at: revision)
    }

    func releaseAppleBarriers(_ barriers: Set<UUID>) {
        for token in barriers {
            shell?.presentationEpoch.resumeContentAdmission(token)
            appleAuthorizationBarriers.remove(token)
        }
    }
}

extension LibraryModel {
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
                    if deferredRefreshes.history {
                        deferredRefreshes.history = false
                        notifyPhotoChange(history: true)
                    }
                } else {
                    notifyPhotoChange()
                }
                browse(libraryBrowse.options)
                runtimeSceneEpoch &+= 1
                errorMessage = error.userFacingMessage
            } catch {
                runtimeRecovery = .unavailable
                errorMessage = "写真ライブラリの操作を中止しました。再起動できなかったため、アプリを開き直してください。"
            }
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
        try await readView()
        // Only the terminal snapshot waits for the windows to settle.
        let preparation = PerformanceTrace.begin(.snapshotPrepare)
        await refreshReads?.value
        PerformanceTrace.end(preparation)
        progress.value = nil // Count-only progress keeps the version; clear it as publish would.
    }

    private func notifyPhotoChange(history: Bool = false) {
        guard runtimeRecovery == .idle, let runtime, executeEffect != nil else { return }
        // Deliver synchronous duplicates once in the next MainActor turn.
        // Once delivery starts, every later notice goes to the Rust state machine.
        if history, enqueuedHistoryNotice {
            return
        }
        enqueuedHistoryNotice = history
        let previous = observerWork.last ?? work
        let barriers = appleAuthorizationBarriers
        let notificationContext = shell?.beginWorkflow()
        observerWork.append(Task {
            if history {
                enqueuedHistoryNotice = false
            }
            defer {
                observerWork.removeFirst()
                resumeDeferredWork()
            }
            do {
                try beforeAppleChange?()
                if history {
                    let requests = try await runtime.update(.object([
                        "type": .string("appleHistoryChanged"),
                        "now": .number(Date().timeIntervalSince1970),
                    ]))
                    // Never queue an Apple check behind a remote request. Rust
                    // owns coalescing through the commit, including native close.
                    if !requests.isEmpty {
                        try await resolveRequests(requests, context: notificationContext)
                    }
                    await previous?.value
                    if started, !Task.isCancelled, albumsRequested {
                        deferredRefreshes.observerAlbums = true
                    }
                    return
                }
                let requests = try await runtime.update(.object(["type": .string("appleChanged")]))
                // Rust has now retired any lost authorization. Native reads
                // still check the current non-hidden asset independently.
                releaseAppleBarriers(barriers)
                let context = barriers.isEmpty ? notificationContext : shell?.beginWorkflow()
                // Rust revocation cannot wait for work. Issued cleanup cannot be dropped on stop.
                await previous?.value
                if !requests.isEmpty {
                    try await readView()
                }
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
