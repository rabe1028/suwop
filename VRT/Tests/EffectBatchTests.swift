import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class EffectBatchTests: XCTestCase {
    func testDeltaRetiresOnlyTouchedSources() {
        let epoch = ContentPresentationEpoch()
        let old = epoch.beginWorkflow()
        let key = AssetKey(provider: .apple, scope: "scope", assetID: "a")
        let other = AssetKey(provider: .apple, scope: "scope", assetID: "b")
        let remote = AssetKey(provider: .immich, scope: "scope", assetID: "a")
        epoch.invalidateApple([])
        XCTAssertTrue(old.permits())
        epoch.invalidateApple([key])
        XCTAssertFalse(old.permits(sourceKeys: [key, other]))
        XCTAssertTrue(old.permits(sourceKeys: [other, remote]))
        XCTAssertTrue(epoch.beginWorkflow().permits(sourceKeys: [key]))
        epoch.invalidate()
        XCTAssertFalse(old.permits(sourceKeys: [other]))
    }

    func testIndependentRequestsOverlapAndFailuresKeepTheirIDs() async throws {
        let requests = try (0 ..< 32).map { index in
            try JSONValue.object([
                "id": .number(Double(index)),
                "effect": .object(["Io": .object(["type": .string("http")])]),
            ]).decode(EffectRequest.self)
        }
        let probe = ConcurrentEffectProbe()
        var replies: [EffectBatch.Reply] = []
        try await EffectBatch.drain(requests, context: nil, execute: probe.execute) { reply in
            replies.append(reply)
            return []
        }
        XCTAssertEqual(probe.peak, 32)
        XCTAssertEqual(Set(replies.map(\.id)), Set(0 ..< 32))
        XCTAssertEqual(replies.filter {
            if case .cancelled? = $0.failure {
                return true
            }
            return false
        }.count, 1)
        let succeeded = replies.filter {
            guard case .null? = $0.value else { return false }
            return $0.failure == nil
        }
        XCTAssertEqual(succeeded.count, 31)
    }

    func testDrainRefillsBeforeSlowRequestAndSerializesNativeBarrier() async throws {
        let requests = try (0 ..< 65).map { index in
            try JSONValue.object([
                "id": .number(Double(index)),
                "effect": .object(["Io": .object(["type": .string(index == 64 ? "native" : "http")])]),
            ]).decode(EffectRequest.self)
        }
        let probe = RefillEffectProbe()
        var resolved: Set<UInt32> = []
        try await EffectBatch.drain(requests, context: nil, execute: probe.execute) { reply in
            resolved.insert(reply.id)
            return []
        }
        XCTAssertEqual(resolved.count, 65)
        XCTAssertLessThanOrEqual(probe.peak, 32)
        XCTAssertTrue(probe.refilledBeforeSlowFinished)
        XCTAssertEqual(probe.activeAtNativeStart, 0)
    }

    func testAppleListingFinishesWhileHTTPIsHeld() async throws {
        let requests = try ["http", "appleChanges", "appleScanNext", "appleScanClose"].enumerated().map { index, kind in
            try JSONValue.object([
                "id": .number(Double(index)),
                "effect": .object(["Io": .object(["type": .string(kind)])]),
            ]).decode(EffectRequest.self)
        }
        let probe = RefillEffectProbe()
        var order: [UInt32] = []
        try await EffectBatch.drain(requests, context: nil, execute: probe.execute) { reply in
            order.append(reply.id)
            return []
        }
        XCTAssertEqual(order, [1, 2, 3, 0])
    }

    func testSessionCancellationAndFailuresKeepTheirWireValues() async throws {
        let requests = try [sessionRequest(1), sessionRequest(2)]
        let error = NSError(domain: NSURLErrorDomain, code: NSURLErrorTimedOut, userInfo: [
            NSLocalizedDescriptionKey: "Timed out reading /private/staged-name.jpg",
        ])
        let labels: [(EffectBatch.FailureLabel, String)] = [
            (.locked, "locked session unavailable"),
            (.protected, "protected operation unavailable"),
            (.archive, "archive operation unavailable"),
        ]
        for (label, expected) in labels {
            var replies: [UInt32: JSONValue] = [:]
            try await EffectBatch.drain(
                requests,
                context: nil,
                session: .init(command: currentCommand, failureLabel: label),
                execute: { operation, _ in
                    if operation.data == .number(1) {
                        throw CancellationError()
                    }
                    throw error
                },
                resolve: { reply in
                    XCTAssertNil(reply.value)
                    replies[reply.id] = try .from(XCTUnwrap(reply.failure))
                    return []
                }
            )
            XCTAssertEqual(replies[1]?["type"], .string("cancelled"))
            XCTAssertEqual(replies[2]?["type"], .string("failed"))
            XCTAssertEqual(replies[2]?["data"], .string(expected))
        }
    }

    func testSessionResolvesEachHTTPReplyBeforeStartingTheNextEffect() async throws {
        let requests = try [sessionRequest(1), sessionRequest(2)]
        let followUp = try sessionRequest(3)
        var order: [String] = []
        try await EffectBatch.drain(
            requests,
            context: nil,
            session: .init(command: currentCommand, failureLabel: .locked),
            execute: { operation, _ in
                let id = try XCTUnwrap(operation.data).decode(UInt32.self)
                order.append("execute \(id)")
                try await Task.sleep(for: .milliseconds(10))
                return .null
            },
            resolve: { reply in
                XCTAssertNil(reply.failure)
                order.append("resolve \(reply.id)")
                return reply.id == 1 ? [followUp] : []
            }
        )
        XCTAssertEqual(order, ["execute 1", "resolve 1", "execute 2", "resolve 2", "execute 3", "resolve 3"])
    }

    private var currentCommand: SessionCommandLane.Command {
        .init(runtimeIsCurrent: { true }, isCurrent: { true }, revocation: false)
    }

    private func sessionRequest(_ id: UInt32) throws -> EffectRequest {
        try JSONValue.object([
            "id": .number(Double(id)),
            "effect": .object(["Io": .object(["type": .string("http"), "data": .number(Double(id))])]),
        ]).decode(EffectRequest.self)
    }
}

@MainActor private final class RefillEffectProbe {
    var active = 0
    var peak = 0
    var started = 0
    var slowFinished = false
    var refilledBeforeSlowFinished = false
    var activeAtNativeStart = -1

    func execute(_ operation: ShellOperation, _: ContentPresentationContext?) async throws -> JSONValue {
        if operation.type != "http" {
            activeAtNativeStart = active
            return .null
        }
        started += 1
        let ordinal = started
        active += 1
        peak = max(peak, active)
        defer { active -= 1 }
        if ordinal == 33 {
            refilledBeforeSlowFinished = !slowFinished
        }
        try await Task.sleep(for: .milliseconds(ordinal == 1 ? 300 : 5))
        if ordinal == 1 {
            slowFinished = true
        }
        return .null
    }
}

@MainActor private final class ConcurrentEffectProbe {
    var active = 0
    var peak = 0
    var started = 0

    func execute(_: ShellOperation, _: ContentPresentationContext?) async throws -> JSONValue {
        active += 1
        started += 1
        let number = started
        peak = max(peak, active)
        defer { active -= 1 }
        try await Task.sleep(for: .milliseconds(50))
        if number == 3 {
            throw CancellationError()
        }
        return .null
    }
}
