import SuwopShell

@MainActor final class SessionCommandLane {
    @MainActor struct Command {
        let runtimeIsCurrent: @MainActor () -> Bool
        let isCurrent: @MainActor () -> Bool

        let revocation: Bool

        var mayStart: Bool {
            runtimeIsCurrent() && (revocation || isCurrent())
        }

        func resolve(
            _ request: EffectRequest,
            runtime: RustRuntime,
            failureMessage: String,
            execute: @MainActor (ShellOperation) async throws -> JSONValue
        ) async throws -> [EffectRequest] {
            try await runtime.requireCurrent(request)
            guard let operation = request.effect["Io"] else { throw CancellationError() }
            let value: JSONValue?
            let failure: ShellFailure?
            do {
                if !revocation, !isCurrent(), !Self.isRemoteCleanup(operation) {
                    try operation.checkCancellation(revoked: true)
                }
                value = try await execute(operation)
                failure = nil
            } catch {
                value = nil
                failure = error is CancellationError ? .cancelled : .failed(failureMessage)
            }
            return try await runtime.resolve(request, value: value, error: failure)
        }

        func drain(
            _ initial: [EffectRequest],
            runtime: RustRuntime,
            failureMessage: String,
            execute: @MainActor (ShellOperation) async throws -> JSONValue,
            synchronize: @MainActor () async -> Void
        ) async throws {
            var requests = initial
            while !requests.isEmpty {
                let request = requests.removeFirst()
                requests += try await resolve(
                    request,
                    runtime: runtime,
                    failureMessage: failureMessage,
                    execute: execute
                )
                await synchronize()
            }
        }

        private static func isRemoteCleanup(_ operation: ShellOperation) -> Bool {
            // A late locked-library login can still return a token that must be locked and logged out.
            guard operation.type == "http", operation.data?["method"].string == "POST",
                  let url = operation.data?["url"].string else { return false }
            return url.hasSuffix("/auth/session/lock") || url.hasSuffix("/auth/logout")
        }
    }

    private var tail: Task<Void, Never>?
    private var independent: [UInt64: Task<Void, Never>] = [:]
    private var sequence: UInt64 = 0
    private var runtime: UInt64 = 0
    private var generation: UInt64 = 0
    private var scenes: [String: UInt64] = [:]
    private var suspended = false

    func invalidate(sceneID: String? = nil) {
        if let sceneID {
            scenes[sceneID, default: 0] &+= 1
        } else {
            generation &+= 1
            scenes.removeAll()
        }
    }

    func retire() {
        suspended = true
        runtime &+= 1
        invalidate()
    }

    func resume() {
        suspended = false
    }

    func enqueueIndependent(
        _ admit: @escaping @MainActor (Command) async -> (@MainActor () async -> Void)?
    ) -> Task<Void, Never> {
        var finish: (@MainActor () async -> Void)?
        let admission = enqueue { finish = await admit($0) }
        let id = sequence
        let task = Task {
            await admission.value
            await finish?()
            independent[id] = nil
        }
        independent[id] = task
        return task
    }

    @discardableResult
    func enqueue(
        sceneID: String? = nil,
        revocation: Bool = false,
        _ operation: @escaping @MainActor (Command) async -> Void
    ) -> Task<Void, Never> {
        let runtime = runtime
        let generation = generation
        let scene = sceneID.flatMap { scenes[$0] }
        let admitted = !suspended
        let command = Command(
            runtimeIsCurrent: { admitted && self.runtime == runtime },
            isCurrent: {
                admitted && self.runtime == runtime && self.generation == generation
                    && sceneID.flatMap { self.scenes[$0] } == scene
            },
            revocation: revocation
        )
        let previous = tail
        sequence &+= 1
        let id = sequence
        let task = Task {
            await previous?.value
            await operation(command)
            if sequence == id {
                tail = nil
            }
        }
        tail = task
        return task
    }
}
