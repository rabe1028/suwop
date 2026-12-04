import Combine
import Foundation
import SuwopShell

/// Shares the ordinary runtime without installing a password session in the
/// ordinary API-key connection. The form's secrets are passed once to Rust.
@MainActor final class ImmichLockedLibrarySession: ObservableObject {
    let visibility = ImmichVisibilityPresentation()
    let videoPlayer = ImmichLockedVideoPlayer()
    let liveSelection = ImmichLockedLiveSelection()
    @Published private(set) var serverAddress: String?
    @Published private(set) var projection: ImmichLockedView?
    @Published private(set) var shielded = true
    @Published private(set) var ownerSceneID: String?
    @Published private(set) var error: String?
    @Published private(set) var connecting = false
    @Published private(set) var busy = false
    @Published private(set) var livePlacementCleanup: LivePlacementCleanup?
    @Published private(set) var livePlacementHistory = LivePlacementHistory()
    @Published private(set) var ordinaryLiveProgress: OrdinaryLiveReadProgress?
    @Published private(set) var ordinaryLiveActions: [OrdinaryLivePairAction] = []
    @Published private(set) var privateMediaCleanup: [PrivateMediaCleanupView] = []
    private let commands = SessionCommandLane()
    private var runtime: RustRuntime?
    private var shell: AppleShell?
    private var publish: (@MainActor (RuntimeSnapshot) -> Void)?
    private(set) var phases: [String: ProtectionScenePhase] = [:]
    private(set) var expectedGrantID: String?
    private var expectedImageID: String?
    private var expectedVideoID: String?
    private var expectedLiveID: String?
    private var liveSelectionRetirement: (id: UUID, task: Task<Void, Never>)?
    private var revision: UInt64 = 0
    private var coreBusy = false
    var pendingPairLock: (key: AssetKey, sceneID: String)?
    private var pendingRefresh: (id: UUID, grantID: String)?
    private var expiryTask: (leaseID: Int64, task: Task<Void, Never>)?
    private var checkTask: (leaseID: Int64, task: Task<Void, Never>)?
    #if SUWOP_VRT
        private(set) var drainedLiveInspectionsForTesting: Set<String> = []
        var executeEffect: (@MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue)?
        var timerEffect: (@MainActor (ImmichLockedTimer) async throws -> Void)?
        var refreshCompleted: (@MainActor (String) -> Void)?
    #endif

    func configure(
        runtime: RustRuntime, shell: AppleShell, publish: @escaping @MainActor (RuntimeSnapshot) -> Void
    ) {
        self.runtime = runtime
        self.shell = shell
        self.publish = publish
        visibility.currentSession = { [weak self] in self?.view(for: $0) }
        visibility.sendEvent = { [weak self] in self?.send($0) }
        shell.immichVisibilityConfirmationCurrent = { [weak self] prompt in
            guard let self, let current = view(for: prompt.sceneID), let runtime = self.runtime else { return false }
            guard current.grantID == prompt.grantID, current.generation == prompt.generation else { return false }
            let live = try await runtime.snapshot().view.immichLockedView
            return view(for: prompt.sceneID)?.grantID == current.grantID && live.state == .open
                && live.sceneID == prompt.sceneID && live.grantID == current.grantID && live.generation == current
                .generation
        }
        shell.livePlacementConfirmationCurrent = { [weak self] prompt in
            guard let self, let runtime = self.runtime, let current = view(for: prompt.sceneID),
                  current.grantID == prompt.grantID, current.generation == prompt.generation else { return false }
            let snapshot = try await runtime.snapshot().view
            guard let issued = snapshot.livePlacementPrompt else { return false }
            return issued.batchID == prompt.batchID && issued.intentDigest == prompt.intentDigest
                && issued.grantID == prompt.grantID && issued.generation == prompt.generation
                && issued.sceneID == prompt.sceneID && view(for: prompt.sceneID)?.grantID == prompt.grantID
                && snapshot.immichLockedView.state == .open
        }
        shell.liveKeepConfirmationCurrent = { [weak self] prompt in
            guard let self, let runtime = self.runtime, let current = view(for: prompt.sceneID),
                  current.grantID == prompt.grantID, current.generation == prompt.generation else { return false }
            let snapshot = try await runtime.snapshot().view
            guard let issued = snapshot.liveKeepPrompt else { return false }
            return try Wire.encoder().encode(issued) == Wire.encoder().encode(prompt)
                && view(for: prompt.sceneID)?.grantID == prompt.grantID
                && snapshot.immichLockedView.state == .open
        }
        shell.immichLockedAccess.configure(runtime: runtime)
        shell.immichLockedVideoAccess.configure(runtime: runtime)
        shell.immichLockedVideoAccess.cancelOtherMedia = { [weak raster = shell.immichLockedAccess] in
            raster?.cancellationHandle()
        }
        shell.immichLockedAccess.beforeRead = { [weak video = shell.immichLockedVideoAccess] in
            await video?.joinCleanup()
        }
        shell.immichLockedVideoAccess.shieldPlayer = { [weak videoPlayer] binding, leaseID in
            videoPlayer?.shield(binding: binding, leaseID: leaseID)
        }
        shell.immichLockedTimerEffect = { [weak self] in self?.schedule($0) }
        shell.immichLockedVideoAccess.acquisitionExpired = { [weak self] pending, leaseID in
            self?.send([
                "type": .string("expireImmichLockedVideoAcquisition"),
                "sceneID": .string(pending.sceneID), "requestID": .string(pending.requestID),
                "generation": .number(Double(pending.generation)), "leaseID": .number(Double(leaseID)),
            ])
        }
        configureLiveSelection(runtime: runtime, shell: shell)
        shell.configureLiveMedia(runtime: runtime)
        shell.immichLockedLiveAccess.acquisitionExpired = { [weak self] pending, leaseID in
            self?.send([
                "type": .string("expireImmichLockedLiveAcquisition"),
                "sceneID": .string(pending.sceneID), "requestID": .string(pending.requestID),
                "generation": .number(Double(pending.generation)), "leaseID": .number(Double(leaseID)),
            ])
        }
    }

    func open(sceneID: String, email: String, password: String, pinCode: String) {
        guard phases[sceneID] == .active, serverAddress != nil, let shell else { return }
        commands.invalidate()
        shield(preservePending: true)
        ownerSceneID = sceneID
        connecting = true
        let id = UUID().uuidString
        expectedGrantID = id
        error = nil
        let context = shell.beginWorkflow()
        commands.enqueue { [self] command in
            let active: [String: JSONValue] = [
                "type": .string("immichLockedSceneChanged"), "sceneID": .string(sceneID), "phase": .string("active"),
            ]
            await start(active, context: context, command: command)?()
            guard command.isCurrent(), expectedGrantID == id, phases[sceneID] == .active else { return }
            shell.immichLockedAccess.activate(sceneID: sceneID)
            shell.immichLockedVideoAccess.activate(sceneID: sceneID)
            shell.immichLockedLiveAccess.activate(sceneID: sceneID)
            let event: [String: JSONValue] = [
                "type": .string("openImmichLocked"), "sceneID": .string(sceneID), "requestID": .string(id),
                "email": .string(email), "password": .string(password), "pinCode": .string(pinCode),
            ]
            await start(event, context: context, command: command)?()
            if command.isCurrent(), expectedGrantID == id {
                connecting = false
                visibility.preparePending(sceneID: sceneID)
                preparePendingPair(sceneID: sceneID)
            }
        }
    }

    func close(sceneID: String? = nil) {
        guard sceneID == nil || sceneID == ownerSceneID else { return }
        discardRuntimePresentation()
        enqueue(["type": .string("closeImmichLocked")], revocation: true)
    }

    func sceneChanged(sceneID: String, phase: ProtectionScenePhase) {
        phases[sceneID] = phase
        guard ownerSceneID == sceneID, let shell else { return }
        shell.immichLockedAccess.sceneChanged(sceneID: sceneID, phase: phase)
        shell.immichLockedVideoAccess.sceneChanged(sceneID: sceneID, phase: phase)
        shell.immichLockedLiveAccess.sceneChanged(sceneID: sceneID, phase: phase)
        if phase != .active {
            commands.invalidate()
            shield()
            expectedGrantID = nil
        }
        enqueue([
            "type": .string("immichLockedSceneChanged"), "sceneID": .string(sceneID),
            "phase": .string(phase.rawValue),
        ], revocation: phase != .active)
    }

    func refresh(sceneID: String) {
        guard !busy, let grant = view(for: sceneID)?.grantID, let shell else { return }
        let refreshID = UUID()
        pendingRefresh = (refreshID, grant)
        busy = true
        let context = shell.beginWorkflow()
        commands.enqueue { [self] command in
            defer {
                if pendingRefresh?.id == refreshID {
                    pendingRefresh = nil
                    busy = coreBusy
                }
            }
            guard pendingRefresh?.id == refreshID, pendingRefresh?.grantID == grant,
                  view(for: sceneID)?.grantID == grant else { return }
            let event: [String: JSONValue] = [
                "type": .string("refreshImmichLocked"), "grantID": .string(grant), "sceneID": .string(sceneID),
            ]
            await start(event, context: context, command: command)?()
            #if SUWOP_VRT
                refreshCompleted?(grant)
            #endif
        }
    }

    func requestImage(entryID: String, sceneID: String) {
        guard let view = view(for: sceneID), let grant = view.grantID else { return }
        liveSelection.cancel()
        let id = UUID().uuidString
        expectedImageID = id
        expectedLiveID = nil
        projection?.live = nil
        projection?.livePending = nil
        shell?.immichLockedLiveAccess.invalidate()
        expectedVideoID = nil
        projection?.video = nil
        projection?.videoPending = nil
        shell?.immichLockedVideoAccess.invalidate()
        projection?.image = nil
        send([
            "type": .string("requestImmichLockedImage"), "entryID": .string(entryID),
            "grantID": .string(grant), "requestID": .string(id),
        ])
    }

    func image(_ access: ImmichLockedImageAccess, sceneID: String) async throws -> PlatformImage {
        guard view(for: sceneID)?.image?.requestID == access.requestID, let shell else { throw CancellationError() }
        let image = try await shell.immichLockedAccess.image(access, sceneID: sceneID)
        guard view(for: sceneID)?.image?.requestID == access.requestID else { throw CancellationError() }
        return image
    }

    func receive(_ snapshot: RuntimeSnapshot) {
        guard snapshot.revision >= revision else { return }
        revision = snapshot.revision
        privateMediaCleanup = snapshot.view.privateMediaCleanup
        coreBusy = snapshot.view.busy
        busy = coreBusy || pendingRefresh != nil
        let address = snapshot.view.state.connection?.address
        serverAddress = address?.isEmpty == false ? address : nil
        var fresh = snapshot.view.immichLockedView
        if fresh.video?.pending.requestID != expectedVideoID {
            fresh.video = nil
        }
        if fresh.videoPending?.requestID != expectedVideoID {
            fresh.videoPending = nil
        }
        if fresh.live?.pending.requestID != expectedLiveID {
            fresh.live = nil
        }
        if fresh.livePending?.requestID != expectedLiveID {
            fresh.livePending = nil
        }
        if fresh.image?.requestID != expectedImageID {
            fresh.image = nil
        }
        if let old = projection?.image, old.stagedID != fresh.image?.stagedID {
            shell?.immichLockedAccess.release(stagedID: old.stagedID)
        }
        let mayRender = ownerSceneID != nil && phases[ownerSceneID ?? ""] == .active
            && fresh.state == .open && fresh.sceneID == ownerSceneID
            && expectedGrantID != nil && fresh.grantID == expectedGrantID
        if projection?.state == .open && !mayRender {
            shield()
        }
        projection = fresh.state == .open && !mayRender ? nil : fresh
        shielded = !mayRender
        shell?.immichLockedVideoAccess.receive(fresh)
        shell?.immichLockedLiveAccess.receive(fresh)
        livePlacementCleanup = snapshot.view.livePlacementCleanup
        livePlacementHistory = mayRender ? snapshot.view.livePlacementHistory : LivePlacementHistory()
        ordinaryLiveActions = snapshot.view.ordinaryLiveActions
        ordinaryLiveProgress = snapshot.view.ordinaryLiveProgress
        error = ownerSceneID == nil ? nil : fresh.error
        visibility.receive(snapshot, sceneID: mayRender ? ownerSceneID : nil)
        if mayRender, let ownerSceneID {
            visibility.preparePending(sceneID: ownerSceneID)
        }
    }

    private func shield(preservePending: Bool = false) {
        livePlacementHistory = LivePlacementHistory()
        if !preservePending {
            pendingPairLock = nil
        }
        liveSelection.cancel()
        pendingRefresh = nil
        busy = coreBusy
        visibility.clear(preservePending: preservePending)
        error = nil
        shielded = true
        connecting = false
        projection = nil
        expectedImageID = nil
        expectedVideoID = nil
        expectedLiveID = nil
        cancelTimers()
        shell?.invalidateImmichLockedPresentations()
    }

    private func fire(_ timer: ImmichLockedTimer) async {
        guard !Task.isCancelled, expectedGrantID == timer.grantID,
              projection?.generation == timer.generation, projection?.leaseID == timer.leaseID,
              phases[ownerSceneID ?? ""] == .active
        else { return }
        if timer.expiry {
            // The local display lease closes before any fallible runtime I/O.
            commands.invalidate()
            shield()
            expectedGrantID = nil
            // A held lease check can renew Rust's lease before this close reaches the lane.
            enqueue(["type": .string("closeImmichLocked")], revocation: true)
        } else {
            guard let runtime, let snapshot = try? await runtime.snapshot() else { return }
            let live = snapshot.view.immichLockedView
            guard !Task.isCancelled, expectedGrantID == timer.grantID,
                  projection?.generation == timer.generation, projection?.leaseID == timer.leaseID,
                  phases[ownerSceneID ?? ""] == .active,
                  live.generation == timer.generation, live.leaseID == timer.leaseID,
                  live.state == .open, live.grantID == timer.grantID, live.sceneID == ownerSceneID
            else { return }
            send([
                "type": .string("checkImmichLockedSession"),
                "grantID": .string(timer.grantID), "generation": .number(Double(timer.generation)),
                "leaseID": .number(Double(timer.leaseID)),
            ])
        }
    }
}

extension ImmichLockedLibrarySession {
    func send(_ event: [String: JSONValue]) {
        enqueue(event)
    }

    @discardableResult
    private func enqueue(_ event: [String: JSONValue], revocation: Bool = false) -> Task<Void, Never>? {
        guard let shell else { return nil }
        let context = shell.beginWorkflow()
        if Self.drainsIndependently(event["type"]?.string, hasMedia: expectedVideoID != nil || expectedLiveID != nil) {
            return commands.enqueueIndependent { [self] command in
                await start(event, context: context, command: command)
            }
        }
        return commands.enqueue(revocation: revocation) { [self] command in
            await start(event, context: context, command: command)?()
        }
    }

    private func start(
        _ event: [String: JSONValue],
        context: ContentPresentationContext,
        command: SessionCommandLane.Command
    ) async -> (@MainActor () async -> Void)? {
        guard command.mayStart, let runtime, let shell,
              shell.immichLockedAccess.prepareSelection(
                  event,
                  imageID: expectedImageID,
                  videoID: expectedVideoID,
                  liveID: expectedLiveID
              )
        else { return nil }
        do {
            let requests = try await runtime.update(.object(event))
            await synchronize(command)
            return { [self] in
                do {
                    try await command.drain(
                        requests, runtime: runtime, failureMessage: "locked session unavailable"
                    ) { operation in
                        #if SUWOP_VRT
                            if let executeEffect {
                                return try await executeEffect(operation, context)
                            }
                        #endif
                        return try await shell.execute(operation, context: context)
                    } synchronize: { await synchronize(command) }
                    #if SUWOP_VRT
                        if event["type"]?.string == "inspectImmichLiveResources", let id = event["requestID"]?.string {
                            drainedLiveInspectionsForTesting.insert(id)
                        }
                    #endif
                } catch { reportFailure(command) }
            }
        } catch {
            reportFailure(command)
            return nil
        }
    }

    private func reportFailure(_ command: SessionCommandLane.Command) {
        if command.isCurrent() {
            error = "ロックされた写真の確認を完了できませんでした。"
        }
    }

    private func synchronize(_ command: SessionCommandLane.Command) async {
        guard command.isCurrent(), let runtime, let snapshot = try? await runtime.snapshot(),
              command.isCurrent() else { return }
        publish?(snapshot)
        receive(snapshot)
    }

    func discardRuntimePresentation(at revision: UInt64? = nil) {
        if let revision {
            commands.retire()
            self.revision = max(self.revision, revision)
        } else {
            commands.invalidate()
        }
        shield()
        ownerSceneID = nil
        expectedGrantID = nil
    }

    func resumeCommands() {
        commands.resume()
    }

    func requestLive(planID: String, sceneID: String, targetSize: CGSize) {
        guard !busy, let view = view(for: sceneID), let grant = view.grantID, let shell else { return }
        guard targetSize.width.isFinite, targetSize.height.isFinite,
              targetSize.width > 0, targetSize.height > 0 else { return }
        let id = UUID().uuidString
        // Shield immediately; retained owners/tasks are joined by cancelOtherMedia before new I/O.
        shell.immichLockedVideoAccess.invalidate()
        do {
            try shell.immichLockedLiveAccess.expect(requestID: id, targetSize: targetSize)
        } catch { return }
        expectedLiveID = id
        expectedImageID = nil
        expectedVideoID = nil
        projection?.image = nil
        projection?.video = nil
        projection?.videoPending = nil
        projection?.live = nil
        projection?.livePending = nil
        send([
            "type": .string("requestImmichLockedLive"), "planID": .string(planID),
            "grantID": .string(grant), "sceneID": .string(sceneID), "requestID": .string(id),
        ])
    }

    func stopLive(sceneID: String) {
        guard ownerSceneID == sceneID else { return }
        liveSelection.cancel()
        guard let id = expectedLiveID else { return }
        expectedLiveID = nil
        projection?.live = nil
        projection?.livePending = nil
        shell?.immichLockedLiveAccess.invalidate()
        send([
            "type": .string("stopImmichLockedLive"),
            "sceneID": .string(sceneID),
            "requestID": .string(id),
            "retryCleanup": .bool(true),
        ])
    }
}

extension ImmichLockedLibrarySession {
    var liveAccess: ImmichLockedLiveNativeAccess? {
        shell?.immichLockedLiveAccess
    }

    var videoAccess: ImmichLockedVideoNativeAccess? {
        shell?.immichLockedVideoAccess
    }

    func requestVideo(entryID: String, sceneID: String) {
        guard !busy, let view = view(for: sceneID), let grant = view.grantID, let shell else { return }
        liveSelection.cancel()
        let id = UUID().uuidString
        expectedVideoID = id
        expectedLiveID = nil
        projection?.live = nil
        projection?.livePending = nil
        shell.immichLockedLiveAccess.invalidate()
        expectedImageID = nil
        projection?.image = nil
        projection?.video = nil
        shell.immichLockedVideoAccess.expect(requestID: id)
        send([
            "type": .string("requestImmichLockedVideo"), "entryID": .string(entryID),
            "grantID": .string(grant), "sceneID": .string(sceneID), "requestID": .string(id),
        ])
    }

    func stopVideo(sceneID: String) {
        guard let id = expectedVideoID else { return }
        expectedVideoID = nil
        projection?.video = nil
        projection?.videoPending = nil
        shell?.immichLockedVideoAccess.invalidate()
        send([
            "type": .string("stopImmichLockedVideo"), "sceneID": .string(sceneID), "requestID": .string(id),
            "retryCleanup": .bool(true),
        ])
    }
}

extension ImmichLockedLibrarySession {
    /// Inspection has no replacement-media transition. Retire Rust ownership before forgetting its IDs.
    /// This task belongs to the session, not the cancellable selection; rapid reselection shares its JOIN.
    private func retireLiveSelection(sceneID: String) -> Task<Void, Never>? {
        guard ownerSceneID == sceneID, let shell else { return nil }
        var stops: [[String: JSONValue]] = []
        if let id = expectedLiveID {
            stops.append([
                "type": .string("stopImmichLockedLive"), "sceneID": .string(sceneID), "requestID": .string(id),
                "retryCleanup": .bool(false),
            ])
        }
        if let id = expectedVideoID {
            stops.append([
                "type": .string("stopImmichLockedVideo"), "sceneID": .string(sceneID), "requestID": .string(id),
                "retryCleanup": .bool(false),
            ])
        }
        expectedLiveID = nil
        expectedVideoID = nil
        let retireRaster = expectedImageID != nil
        expectedImageID = nil
        projection?.live = nil
        projection?.livePending = nil
        projection?.video = nil
        projection?.videoPending = nil
        projection?.image = nil
        shell.immichLockedLiveAccess.invalidate()
        shell.immichLockedVideoAccess.invalidate()
        guard retireRaster || !stops.isEmpty else { return liveSelectionRetirement?.task }
        let id = UUID(), context = shell.beginWorkflow()
        let task = commands.enqueue { [self] command in
            defer {
                if liveSelectionRetirement?.id == id {
                    liveSelectionRetirement = nil
                }
            }
            if command.isCurrent(), retireRaster {
                shell.immichLockedAccess.invalidate()
            }
            for stop in stops {
                await start(stop, context: context, command: command)?()
            }
        }
        liveSelectionRetirement = (id, task)
        return task
    }

    private func configureLiveSelection(runtime: RustRuntime, shell: AppleShell) {
        liveSelection.configure(
            runtime: runtime,
            current: { [weak self] in self?.view(for: $0) },
            inspect: { [weak self] event in
                guard let task = self?.enqueue(event) else { throw CancellationError() }
                await task.value
            },
            begin: { [weak self] sceneID in self?.retireLiveSelection(sceneID: sceneID) },
            request: { [weak self] planID, sceneID, size in
                self?.requestLive(planID: planID, sceneID: sceneID, targetSize: size)
            }
        )
    }
}

extension ImmichLockedLibrarySession {
    private func cancelTimers() {
        expiryTask?.task.cancel()
        checkTask?.task.cancel()
        expiryTask = nil
        checkTask = nil
    }

    private func schedule(_ timer: ImmichLockedTimer) {
        guard expectedGrantID == timer.grantID, projection?.generation == timer.generation,
              projection?.leaseID == timer.leaseID else { return }
        let previous = timer.expiry ? expiryTask : checkTask
        guard previous?.leaseID != timer.leaseID else { return }
        if timer.expiry {
            shell?.immichLockedLiveAccess.deadline(
                grantID: timer.grantID,
                generation: timer.generation,
                leaseID: timer.leaseID,
                deadline: timer.deadline
            )
            shell?.immichLockedVideoAccess.deadline(
                grantID: timer.grantID,
                generation: timer.generation,
                leaseID: timer.leaseID,
                deadline: timer.deadline
            )
        }
        let task = Task { [weak self] in
            do {
                #if SUWOP_VRT
                    if let effect = self?.timerEffect {
                        try await effect(timer)
                    } else {
                        try await ContinuousClock().sleep(until: timer.deadline.monotonic, tolerance: .zero)
                    }
                #else
                    try await ContinuousClock().sleep(until: timer.deadline.monotonic, tolerance: .zero)
                #endif
                try Task.checkCancellation()
                await self?.fire(timer)
            } catch { return }
        }
        previous?.task.cancel()
        if timer.expiry {
            expiryTask = (timer.leaseID, task)
        } else {
            checkTask = (timer.leaseID, task)
        }
    }
}
