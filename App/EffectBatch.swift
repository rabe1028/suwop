import Foundation
import SuwopShell

/// Executes only the independent requests already issued by Rust. The caller
/// bounds each batch and keeps non-HTTP native operations serialized.
@MainActor enum EffectBatch {
    struct Reply: Sendable {
        let request: EffectRequest
        var id: UInt32 {
            request.id
        }

        let value: JSONValue?
        let failure: ShellFailure?
    }

    /// Refill each free HTTP slot immediately. A native effect is a barrier:
    /// it cannot start until the earlier HTTP requests have all resolved.
    static func drain(
        _ initial: [EffectRequest],
        context: ContentPresentationContext?,
        execute: @escaping @MainActor @Sendable (ShellOperation, ContentPresentationContext?) async throws -> JSONValue,
        admit: @escaping @MainActor @Sendable (EffectRequest) async throws -> Void = { _ in },
        resolve: @escaping @MainActor (Reply) async throws -> [EffectRequest]
    ) async throws {
        try await withThrowingTaskGroup(of: Reply.self) { group in
            var pending = initial
            var active = 0
            while !pending.isEmpty || active > 0 {
                while active < 32, pending.first?.effect["Io"]?.type == "http" {
                    let request = pending.removeFirst()
                    group.addTask { try await perform(request, context: context, execute: execute, admit: admit) }
                    active += 1
                }
                if active > 0, let reply = try await group.next() {
                    active -= 1
                    pending += try await resolve(reply)
                } else if !pending.isEmpty {
                    let request = pending.removeFirst()
                    let reply = try await perform(request, context: context, execute: execute, admit: admit)
                    pending += try await resolve(reply)
                }
            }
        }
    }

    static func drainRuntime(
        _ initial: [EffectRequest],
        runtime: RustRuntime,
        context: ContentPresentationContext?,
        execute: @escaping @MainActor @Sendable (ShellOperation, ContentPresentationContext?) async throws -> JSONValue,
        didResolve: @escaping @MainActor () async throws -> Void
    ) async throws {
        PerformanceTrace.startMonitoring()
        let refreshSpan = PerformanceTrace.begin(.refresh)
        defer {
            PerformanceTrace.end(refreshSpan)
            PerformanceTrace.export()
        }
        try await drain(
            initial,
            context: context,
            execute: execute,
            admit: { try await runtime.requireCurrent($0) },
            resolve: { reply in
                let requests = try await resolve(reply, runtime: runtime)
                try await didResolve()
                return requests
            }
        )
    }

    private static func resolve(_ reply: Reply, runtime: RustRuntime) async throws -> [EffectRequest] {
        let span = PerformanceTrace.begin(.resolve)
        defer { PerformanceTrace.end(span) }
        return try await runtime.resolve(reply.request, value: reply.value, error: reply.failure)
    }

    private static func perform(
        _ request: EffectRequest,
        context: ContentPresentationContext?,
        execute: @escaping @MainActor @Sendable (ShellOperation, ContentPresentationContext?) async throws -> JSONValue,
        admit: @escaping @MainActor @Sendable (EffectRequest) async throws -> Void
    ) async throws -> Reply {
        try await admit(request)
        guard let operation = request.effect["Io"] else {
            return Reply(request: request, value: nil, failure: .failed("未知の Rust effect です。"))
        }
        let span = PerformanceTrace.begin(operation.type == "http" ? .http : .nativeEffect)
        defer { PerformanceTrace.end(span) }
        do {
            return try await Reply(request: request, value: execute(operation, context), failure: nil)
        } catch is CancellationError {
            return Reply(request: request, value: nil, failure: .cancelled)
        } catch {
            return Reply(request: request, value: nil, failure: .failed(error.localizedDescription))
        }
    }

    static func execute(
        _ requests: [EffectRequest],
        context: ContentPresentationContext?,
        execute: @escaping @MainActor @Sendable (ShellOperation, ContentPresentationContext?) async throws -> JSONValue
    ) async -> [Reply] {
        await withTaskGroup(of: Reply.self) { group in
            for request in requests {
                group.addTask {
                    guard let operation = request.effect["Io"] else {
                        return Reply(request: request, value: nil, failure: .failed("未知の Rust effect です。"))
                    }
                    do {
                        return try await Reply(request: request, value: execute(operation, context), failure: nil)
                    } catch is CancellationError {
                        return Reply(request: request, value: nil, failure: .cancelled)
                    } catch {
                        return Reply(request: request, value: nil, failure: .failed(error.localizedDescription))
                    }
                }
            }
            var results: [Reply] = []
            for await result in group {
                results.append(result)
            }
            return results
        }
    }
}
