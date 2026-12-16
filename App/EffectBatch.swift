import Foundation
import SuwopShell

@MainActor enum EffectBatch {
    typealias Executor = @MainActor @Sendable (ShellOperation, ContentPresentationContext?) async throws -> JSONValue

    enum FailureLabel: String {
        case locked = "locked session unavailable"
        case protected = "protected operation unavailable"
        case archive = "archive operation unavailable"
    }

    struct Session {
        let command: SessionCommandLane.Command
        let failureLabel: FailureLabel
    }

    struct Reply: Sendable {
        let request: EffectRequest
        var id: UInt32 {
            request.id
        }

        let value: JSONValue?
        let failure: ShellFailure?
    }

    private static func isAppleListing(_ operation: ShellOperation?) -> Bool {
        switch operation?.kind?.appleShellRoute {
        case .photo(.appleChanges), .photo(.appleScanOpen), .photo(.appleScanNext), .photo(.appleScanClose): true
        default: false
        }
    }

    static func drain(
        _ initial: [EffectRequest],
        runtime: RustRuntime? = nil,
        context: ContentPresentationContext?,
        session: Session? = nil,
        execute: @escaping Executor,
        deferEffect: (@MainActor (EffectRequest, ShellOperation) -> Bool)? = nil,
        resolve: @MainActor (Reply) async throws -> [EffectRequest]
    ) async throws {
        try await withThrowingTaskGroup(of: Reply.self) { group in
            var pending = initial
            var active = 0
            while !pending.isEmpty || active > 0 {
                while session == nil, active < 32, pending.first?.effect["Io"]?.type == "http" {
                    let request = pending.removeFirst()
                    group.addTask {
                        try await perform(request, runtime: runtime, session: nil) { try await execute($0, context) }
                    }
                    active += 1
                }
                // Only read-only Apple listing can overlap remote I/O. Keep
                // the native barrier for writes, presentations and cleanup.
                let listing = Self.isAppleListing(pending.first?.effect["Io"])
                if active > 0, !listing, let reply = try await group.next() {
                    active -= 1
                    pending += try await resolve(reply)
                } else if !pending.isEmpty {
                    let request = pending.removeFirst()
                    if let operation = request.effect["Io"], deferEffect?(request, operation) == true {
                        continue
                    }
                    let reply = try await perform(request, runtime: runtime, session: session) {
                        try await execute($0, context)
                    }
                    pending += try await resolve(reply)
                }
            }
        }
    }

    static func drainRuntime(
        _ initial: [EffectRequest],
        runtime: RustRuntime,
        context: ContentPresentationContext?,
        execute: @escaping Executor,
        didResolve: @MainActor () async throws -> Void
    ) async throws {
        PerformanceTrace.startMonitoring()
        let refreshSpan = PerformanceTrace.begin(.refresh)
        defer {
            PerformanceTrace.end(refreshSpan)
            PerformanceTrace.export()
        }
        try await Self.drain(initial, runtime: runtime, context: context, execute: execute) { reply in
            let requests = try await resolve(reply, runtime: runtime, traced: true)
            try await didResolve()
            return requests
        }
    }

    static func drainSession(
        _ initial: [EffectRequest],
        runtime: RustRuntime,
        session: Session,
        deferEffect: (@MainActor (EffectRequest, ShellOperation) -> Bool)? = nil,
        execute: @escaping @MainActor @Sendable (ShellOperation) async throws -> JSONValue,
        synchronize: @MainActor () async -> Void
    ) async throws {
        try await drain(
            initial,
            runtime: runtime,
            context: nil,
            session: session,
            execute: { operation, _ in try await execute(operation) },
            deferEffect: deferEffect,
            resolve: { reply in
                let requests = try await resolve(reply, runtime: runtime, traced: false)
                await synchronize()
                return requests
            }
        )
    }

    static func resolveDeferred(
        _ request: EffectRequest,
        result: Result<JSONValue, Error>,
        runtime: RustRuntime,
        session: Session
    ) async throws -> [EffectRequest] {
        let reply = try await Self.perform(request, runtime: runtime, session: session) { _ in try result.get() }
        return try await resolve(reply, runtime: runtime, traced: false)
    }

    private static func resolve(_ reply: Reply, runtime: RustRuntime, traced: Bool) async throws -> [EffectRequest] {
        let span = traced ? PerformanceTrace.begin(.resolve) : nil
        defer {
            if let span {
                PerformanceTrace.end(span)
            }
        }
        return try await runtime.resolve(reply.request, value: reply.value, error: reply.failure)
    }

    private static func perform(
        _ request: EffectRequest,
        runtime: RustRuntime?,
        session: Session?,
        execute: @MainActor (ShellOperation) async throws -> JSONValue
    ) async throws -> Reply {
        if let runtime {
            try await runtime.requireCurrent(request)
        }
        guard let operation = request.effect["Io"] else {
            if session != nil {
                throw CancellationError()
            }
            return Reply(request: request, value: nil, failure: .failed("未知の Rust effect です。"))
        }
        let span = session == nil ? PerformanceTrace.begin(operation.type == "http" ? .http : .nativeEffect) : nil
        defer {
            if let span {
                PerformanceTrace.end(span)
            }
        }
        do {
            try session?.command.checkExecution(of: operation)
            return try await Reply(request: request, value: execute(operation), failure: nil)
        } catch {
            return Reply(
                request: request,
                value: nil,
                failure: ShellFailure(executionError: error, failureMessage: session?.failureLabel.rawValue)
            )
        }
    }
}
