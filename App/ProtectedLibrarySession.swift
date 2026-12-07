import Combine
import Foundation
import SuwopShell

/// One session shares the canonical runtime across windows. Only the scene named
/// by Rust's current grant may render its protected projection.
@MainActor final class ProtectedLibrarySession: ObservableObject {
    private static let operationUnavailable = "protected operation unavailable"
    @Published private(set) var projection: ProtectedView?
    @Published private(set) var shielded = true
    @Published private(set) var ownerSceneID: String?
    @Published private(set) var error: String?
    @Published private(set) var isMutating = false
    @Published private(set) var persistenceUncertain = false
    private var phases: [String: ProtectionScenePhase] = [:]
    private let commands = SessionCommandLane()
    private var runtime: RustRuntime?
    private var shell: AppleShell?
    private var publish: (@MainActor (RuntimeSnapshot) -> Void)?
    private var publishedRevision: UInt64 = 0
    private var invalidateImages: (@MainActor () -> Void)?
    private var expectedChallengeID: String?
    private var openingChallenge = false
    private var expectedImageRequestID: String?
    #if SUWOP_VRT
        var executeEffect: (@MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue)?
    #endif

    func configure(
        runtime: RustRuntime,
        shell: AppleShell,
        invalidateImages: (@MainActor () -> Void)? = nil,
        publish: @escaping @MainActor (RuntimeSnapshot) -> Void
    ) {
        self.runtime = runtime
        self.shell = shell
        self.publish = publish
        self.invalidateImages = invalidateImages
        shell.protectedAccess.configure(runtime: runtime)
    }

    func view(for sceneID: String) -> ProtectedView? {
        guard !shielded, ownerSceneID == sceneID, phases[sceneID] == .active,
              projection?.state == .open, projection?.sceneID == sceneID,
              projection?.grantID == expectedChallengeID, expectedChallengeID != nil
        else { return nil }
        return projection
    }

    func isAuthenticating(in sceneID: String) -> Bool {
        ownerSceneID == sceneID && openingChallenge
    }

    func begin(sceneID: String, purpose: ProtectedPurpose) {
        guard phases[sceneID] == .active, let shell else { return }
        commands.invalidate()
        shielded = true
        projection = nil
        expectedImageRequestID = nil
        invalidateImages?()
        error = nil
        let id = UUID().uuidString
        expectedChallengeID = id
        openingChallenge = true
        ownerSceneID = sceneID
        shell.invalidateProtectedPresentations()
        shell.protectedAccess.invalidate(cancelAuthentication: true)
        shell.protectedAccess.prepareChallenge(id: id, sceneID: sceneID)
        let context = shell.beginWorkflow()
        commands.enqueue { [self] command in
            let active: [String: JSONValue] = [
                "type": .string("protectedSceneChanged"), "sceneID": .string(sceneID), "phase": .string("active"),
            ]
            await run(active, context: context, command: command)
            guard command.isCurrent(), expectedChallengeID == id else { return }
            let event: [String: JSONValue] = [
                "type": .string("beginProtectedAccess"), "sceneID": .string(sceneID),
                "challengeID": .string(id), "purpose": .string(purpose.rawValue),
            ]
            await run(event, context: context, command: command)
        }
    }

    func sceneChanged(sceneID: String, phase: ProtectionScenePhase) {
        let preserveChallenge = phase == .inactive && openingChallenge
        phases[sceneID] = phase
        guard ownerSceneID == sceneID, let shell else { return }
        if phase != .active {
            shielded = true
            projection = nil
            expectedImageRequestID = nil
            if !preserveChallenge {
                commands.invalidate()
                expectedChallengeID = nil
                openingChallenge = false
            }
            invalidateImages?()
            shell.invalidateProtectedPresentations()
        }
        shell.protectedAccess.sceneChanged(id: sceneID, phase: phase)
        send([
            "type": .string("protectedSceneChanged"), "sceneID": .string(sceneID),
            "phase": .string(phase.rawValue),
        ], revocation: true)
    }

    func close(sceneID: String? = nil) {
        guard sceneID == nil || ownerSceneID == sceneID else { return }
        discardRuntimePresentation()
        send(["type": .string("lockProtectedAccess")], revocation: true)
    }

    func discardRuntimePresentation(at revision: UInt64? = nil) {
        if let revision {
            commands.retire()
            publishedRevision = max(publishedRevision, revision)
        } else {
            commands.invalidate()
        }
        error = nil
        shielded = true
        projection = nil
        expectedImageRequestID = nil
        expectedChallengeID = nil
        openingChallenge = false
        invalidateImages?()
        ownerSceneID = nil
        shell?.invalidateProtectedPresentations()
        shell?.protectedAccess.invalidate(cancelAuthentication: true)
    }

    func resumeCommands() {
        commands.resume()
    }

    func protect(keys: [AssetKey], sceneID: String) {
        guard !isMutating, let grant = view(for: sceneID), grant.purpose == .protect,
              let id = grant.grantID else { return }
        guard let shell else { return }
        isMutating = true
        let context = shell.beginWorkflow()
        commands.enqueue { [self] command in
            defer { isMutating = false }
            let event: [String: JSONValue] = [
                "type": .string("protectPhotos"), "keys": (try? .from(keys)) ?? .null,
                "operationID": .string(UUID().uuidString), "grantID": .string(id),
            ]
            await run(event, context: context, command: command)
            if command.isCurrent(), error == nil {
                close(sceneID: sceneID)
            }
        }
    }

    func unprotect(entryID: String, sceneID: String) {
        guard !isMutating, let grant = view(for: sceneID), let id = grant.grantID, let shell else { return }
        isMutating = true
        let context = shell.beginWorkflow()
        commands.enqueue { [self] command in
            defer { isMutating = false }
            let event: [String: JSONValue] = [
                "type": .string("unprotectPhotos"), "ids": .array([.string(entryID)]),
                "operationID": .string(UUID().uuidString), "grantID": .string(id),
            ]
            await run(event, context: context, command: command)
        }
    }

    func reconcile(sceneID: String) {
        guard !isMutating, let grant = view(for: sceneID), grant.canRecover,
              let id = grant.grantID, let shell else { return }
        isMutating = true
        let context = shell.beginWorkflow()
        commands.enqueue { [self] command in
            defer { isMutating = false }
            let event: [String: JSONValue] = [
                "type": .string("reconcileProtectedState"), "grantID": .string(id),
            ]
            await run(event, context: context, command: command)
        }
    }

    func requestImage(entryID: String, sceneID: String) {
        guard let grant = view(for: sceneID), let id = grant.grantID else { return }
        let requestID = UUID().uuidString
        expectedImageRequestID = requestID
        projection?.image = nil
        shell?.protectedAccess.expectImageRequest(requestID)
        send([
            "type": .string("requestProtectedImage"), "entryID": .string(entryID),
            "requestID": .string(requestID), "grantID": .string(id), "kind": .string("preview"),
        ])
    }

    func image(_ access: ProtectedImageAccess, sceneID: String) async throws -> PlatformImage {
        guard view(for: sceneID)?.image?.requestID == access.requestID, let shell else { throw CancellationError() }
        let image = try await shell.protectedAccess.image(access, sceneID: sceneID)
        guard view(for: sceneID)?.image?.requestID == access.requestID else { throw CancellationError() }
        return image
    }

    private func send(_ event: [String: JSONValue], revocation: Bool = false) {
        guard let shell else { return }
        let context = shell.beginWorkflow()
        commands.enqueue(revocation: revocation) { [self] command in
            await run(event, context: context, command: command)
        }
    }

    private func run(
        _ event: [String: JSONValue],
        context: ContentPresentationContext,
        command: SessionCommandLane.Command
    ) async {
        guard command.mayStart, let runtime else { return }
        await drain(context: context, command: command) { try await runtime.update(.object(event)) }
    }

    private func drain(
        context: ContentPresentationContext,
        command: SessionCommandLane.Command,
        start: @MainActor () async throws -> [EffectRequest]
    ) async {
        guard command.runtimeIsCurrent(), let runtime, let shell else { return }
        do {
            var requests = try await start()
            await synchronize(command)
            while !requests.isEmpty {
                let request = requests.removeFirst()
                if let operation = request.effect["Io"], operation.kind == .authenticateProtected {
                    authenticate(request, operation: operation, context: context, command: command)
                    continue
                }
                requests += try await command.resolve(
                    request,
                    runtime: runtime,
                    failureMessage: Self.operationUnavailable
                ) { operation in
                    try await execute(operation, context: context, shell: shell)
                }
                await synchronize(command)
            }
        } catch {
            if command.isCurrent() {
                self.error = "保護された写真の操作を完了できませんでした。"
            }
        }
    }

    private func authenticate(
        _ request: EffectRequest,
        operation: ShellOperation,
        context: ContentPresentationContext,
        command: SessionCommandLane.Command
    ) {
        guard let runtime, let shell else { return }
        // Waiting for the native prompt in the lane would block Rust's scene events.
        Task {
            let result: Result<JSONValue, Error>
            do {
                try await runtime.requireCurrent(request)
                guard command.isCurrent() else { throw CancellationError() }
                result = try await .success(execute(operation, context: context, shell: shell))
            } catch {
                result = .failure(error)
            }
            commands.enqueue { [self] _ in
                await drain(context: context, command: command) {
                    try await command.resolve(
                        request,
                        runtime: runtime,
                        failureMessage: Self.operationUnavailable
                    ) { _ in try result.get() }
                }
            }
        }
    }

    private func execute(
        _ operation: ShellOperation, context: ContentPresentationContext, shell: AppleShell
    ) async throws -> JSONValue {
        #if SUWOP_VRT
            if let executeEffect {
                return try await executeEffect(operation, context)
            }
        #endif
        return try await shell.execute(operation, context: context)
    }

    private func synchronize(_ command: SessionCommandLane.Command) async {
        guard command.isCurrent(), let runtime else { return }
        do {
            let snapshot = try await runtime.snapshot()
            guard command.isCurrent() else { return }
            publish?(snapshot)
            receive(snapshot)
        } catch {
            if command.isCurrent() {
                shielded = true
            }
        }
    }

    /// Ordinary refresh and workflow progress use the same projection boundary.
    /// This never publishes back to LibraryModel, avoiding a recursive update.
    func receive(_ snapshot: RuntimeSnapshot) {
        guard snapshot.revision >= publishedRevision else { return }
        publishedRevision = snapshot.revision
        var fresh = snapshot.view.protectedView
        if fresh.image?.requestID != expectedImageRequestID {
            fresh.image = nil
        }
        persistenceUncertain = fresh.persistenceUncertain
        if let previous = projection?.image, previous.stagedID != fresh.image?.stagedID {
            shell?.protectedAccess.release(stagedID: previous.stagedID)
        }
        let mayRender = ownerSceneID != nil && phases[ownerSceneID ?? ""] == .active
            && fresh.state == .open && fresh.sceneID == ownerSceneID
            && expectedChallengeID != nil && fresh.grantID == expectedChallengeID
        projection = fresh.state == .open && !mayRender ? nil : fresh
        error = ownerSceneID == nil ? nil : fresh.error
        shielded = !mayRender
        if mayRender {
            openingChallenge = false
        } else if fresh.state == .locked, fresh.error != nil {
            openingChallenge = false
        }
    }
}
