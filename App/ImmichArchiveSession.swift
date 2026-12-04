import Combine
import Foundation
import SuwopShell

@MainActor final class ImmichArchiveSession: ObservableObject {
    @Published private(set) var projection: ImmichArchiveView?
    @Published private(set) var busy = false
    @Published private(set) var connected = false
    private let commands = SessionCommandLane()
    private var runtime: RustRuntime?
    private var shell: AppleShell?
    private var phases: [String: ProtectionScenePhase] = [:]
    private var publish: (@MainActor (RuntimeSnapshot) -> Void)?
    private var revision: UInt64 = 0
    private var pendingCommands = 0
    private var coreBusy = false
    #if SUWOP_VRT
        var beforeCommand: (@MainActor () async -> Void)?
        var executeEffect: (@MainActor (ShellOperation, ContentPresentationContext) async throws -> JSONValue)?
    #endif

    func configure(runtime: RustRuntime, shell: AppleShell, publish: @escaping @MainActor (RuntimeSnapshot) -> Void) {
        self.runtime = runtime
        self.shell = shell
        self.publish = publish
        shell.archiveAccess.configure(runtime: runtime)
    }

    func view(for sceneID: String) -> ImmichArchiveView? {
        guard phases[sceneID] == .active, projection?.sceneID == sceneID else { return nil }
        return projection
    }

    func receive(_ snapshot: RuntimeSnapshot) {
        guard snapshot.revision >= revision else { return }
        revision = snapshot.revision
        connected = snapshot.view.remoteVersion != nil
        coreBusy = snapshot.view.busy
        busy = coreBusy || pendingCommands > 0
        if let generation = projection?.generation, generation != snapshot.view.immichArchiveView.generation {
            shell?.archiveConfirmation.invalidate()
        }
        let fresh = snapshot.view.immichArchiveView
        projection = fresh.sceneID.flatMap { shell?.archiveAccess.isClosed(sceneID: $0) } == true ? nil : fresh
        shell?.archiveAccess.receive(snapshot)
    }

    func sceneChanged(sceneID: String, phase: ProtectionScenePhase) {
        phases[sceneID] = phase
        shell?.archiveAccess.sceneChanged(sceneID: sceneID, phase: phase)
        if phase != .active {
            commands.invalidate(sceneID: sceneID)
            shell?.archiveConfirmation.invalidate(sceneID: sceneID)
        }
        let event: [String: JSONValue] = [
            "type": .string("immichArchiveSceneChanged"), "sceneID": .string(sceneID), "phase": .string(phase.rawValue),
        ]
        send(event, sceneID: sceneID, revocation: true)
    }

    func open(sceneID: String) {
        guard !busy else { return }
        command(nil, sceneID: sceneID)
    }

    func close(sceneID: String) {
        commands.invalidate(sceneID: sceneID)
        shell?.archiveAccess.close(sceneID: sceneID)
        shell?.archiveConfirmation.invalidate(sceneID: sceneID)
        if projection?.sceneID == sceneID {
            projection = nil
        }
        send(["type": .string("closeImmichArchive"), "sceneID": .string(sceneID)], sceneID: sceneID, revocation: true)
    }

    func revokeForConnectionChange(retiredAt: UInt64? = nil) {
        if let retiredAt {
            commands.retire()
            revision = max(revision, retiredAt)
        } else {
            commands.invalidate()
        }
        connected = false
        projection = nil
        for sceneID in phases.keys {
            shell?.archiveAccess.close(sceneID: sceneID)
        }
        shell?.archiveConfirmation.invalidate()
    }

    func resumeCommands() {
        commands.resume()
    }

    func prepare(key: AssetKey, to: ImmichArchiveDestination, sceneID: String) {
        prepareOperation(key: key, to: to, sceneID: sceneID, operationID: UUID().uuidString)
    }

    #if SUWOP_VRT
        func prepare(key: AssetKey, to: ImmichArchiveDestination, sceneID: String, operationID: String) {
            prepareOperation(key: key, to: to, sceneID: sceneID, operationID: operationID)
        }
    #endif

    private func prepareOperation(key: AssetKey, to: ImmichArchiveDestination, sceneID: String, operationID: String) {
        guard !busy else { return }
        command([
            "type": .string("prepareImmichArchive"), "key": (try? .from(key)) ?? .null,
            "to": .string(to.rawValue), "operationID": .string(operationID), "sceneID": .string(sceneID),
        ], sceneID: sceneID)
    }

    func inspect(recordID: String, sceneID: String) {
        guard !busy else { return }
        command(
            ["type": .string("inspectImmichArchive"), "recordID": .string(recordID), "sceneID": .string(sceneID)],
            sceneID: sceneID
        )
    }

    func recover(sceneID: String) {
        guard !busy else { return }
        command(["type": .string("recoverImmichArchiveState"), "sceneID": .string(sceneID)], sceneID: sceneID)
    }

    private func command(_ event: [String: JSONValue]?, sceneID: String) {
        guard phases[sceneID] == .active, let shell else { return }
        let context = shell.beginWorkflow()
        pendingCommands += 1
        busy = true
        commands.enqueue(sceneID: sceneID) { [self] command in
            defer { pendingCommands -= 1
                busy = coreBusy || pendingCommands > 0
            }
            guard command.isCurrent(), phases[sceneID] == .active, context.permits() else { return }
            #if SUWOP_VRT
                await beforeCommand?()
                guard command.isCurrent(), phases[sceneID] == .active, context.permits() else { return }
            #endif
            shell.archiveAccess.activate(sceneID: sceneID)
            let open: [String: JSONValue] = ["type": .string("openImmichArchive"), "sceneID": .string(sceneID)]
            await run(event ?? open, context: context, command: command)
        }
    }

    private func send(_ event: [String: JSONValue], sceneID: String, revocation: Bool) {
        guard let shell else { return }
        let context = shell.beginWorkflow()
        commands.enqueue(sceneID: sceneID, revocation: revocation) { [self] command in
            await run(event, context: context, command: command)
        }
    }

    private func run(
        _ event: [String: JSONValue],
        context: ContentPresentationContext,
        command: SessionCommandLane.Command
    ) async {
        guard command.mayStart, let runtime, let shell else { return }
        do {
            var requests = try await runtime.update(.object(event))
            await synchronize(command)
            while !requests.isEmpty {
                let request = requests.removeFirst()
                requests += try await command.resolve(
                    request,
                    runtime: runtime,
                    failureMessage: "archive operation unavailable"
                ) { operation in
                    #if SUWOP_VRT
                        if let executeEffect {
                            return try await executeEffect(operation, context)
                        }
                    #endif
                    return try await shell.execute(operation, context: context)
                }
                await synchronize(command)
            }
        } catch { await synchronize(command) }
    }

    private func synchronize(_ command: SessionCommandLane.Command) async {
        guard command.isCurrent(), let runtime, let snapshot = try? await runtime.snapshot(),
              command.isCurrent() else { return }
        publish?(snapshot)
        receive(snapshot)
    }
}
