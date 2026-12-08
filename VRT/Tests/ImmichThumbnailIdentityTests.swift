import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class ImmichThumbnailIdentityTests: XCTestCase {
    @MainActor func testInvalidationPreventsAHeldProbeFromRepopulatingTheCache() async throws {
        let cache = ImmichThumbnailIdentityCache()
        var probes = 0
        var held: CheckedContinuation<HttpResponse, Never>?
        let response = HttpResponse(body: .object(["id": .string("synthetic-owner")]), path: nil, status: 200)
        let first = Task { @MainActor in
            try await cache.response(scope: "scope", account: "key", credential: "value") {
                probes += 1
                return await withCheckedContinuation { held = $0 }
            }
        }
        while held == nil {
            await Task.yield()
        }
        cache.invalidate()
        held?.resume(returning: response)
        held = nil
        _ = try await first.value
        _ = try await cache.response(scope: "scope", account: "key", credential: "value") {
            probes += 1
            return response
        }
        XCTAssertEqual(probes, 2)
    }

    @MainActor func testFailedIdentityResponseIsProbedAgainInsteadOfReused() async throws {
        let cache = ImmichThumbnailIdentityCache()
        var probes = 0
        let unavailable = HttpResponse(body: .null, path: nil, status: 503)
        let ok = HttpResponse(body: .object(["id": .string("synthetic-owner")]), path: nil, status: 200)
        let first = try await cache.response(scope: "scope", account: "key", credential: "value") {
            probes += 1
            return unavailable
        }
        let second = try await cache.response(scope: "scope", account: "key", credential: "value") {
            probes += 1
            return ok
        }
        XCTAssertEqual(first.status, 503)
        XCTAssertEqual(second.status, 200)
        XCTAssertEqual(probes, 2)
    }

    @MainActor func testConcurrentRastersShareIdentityButCredentialAndScopeChangesRequireFreshProbes() async throws {
        let cache = ImmichThumbnailIdentityCache()
        var probes = 0
        var held: CheckedContinuation<HttpResponse, Never>?
        let response = HttpResponse(body: .object(["id": .string("synthetic-owner")]), path: nil, status: 200)
        let first = Task { @MainActor in
            try await cache.response(scope: "scope-a", account: "key-a", credential: "value-a") {
                probes += 1
                return await withCheckedContinuation { held = $0 }
            }
        }
        while held == nil {
            await Task.yield()
        }
        let second = Task { @MainActor in
            try await cache.response(scope: "scope-a", account: "key-a", credential: "value-a") {
                probes += 1
                return response
            }
        }
        for _ in 0 ..< 5 {
            await Task.yield()
        }
        XCTAssertEqual(probes, 1)
        held?.resume(returning: response)
        held = nil
        _ = try await first.value
        _ = try await second.value
        _ = try await cache.response(scope: "scope-a", account: "key-a", credential: "value-a") {
            probes += 1
            return response
        }
        XCTAssertEqual(probes, 1)
        _ = try await cache.response(scope: "scope-a", account: "key-a", credential: "changed-value") {
            probes += 1
            return response
        }
        _ = try await cache.response(scope: "scope-b", account: "key-a", credential: "changed-value") {
            probes += 1
            return response
        }
        _ = try await cache.response(scope: "scope-b", account: "key-b", credential: "changed-value") {
            probes += 1
            return response
        }
        XCTAssertEqual(probes, 4)
        cache.invalidate()
        _ = try await cache.response(scope: "scope-b", account: "key-b", credential: "changed-value") {
            probes += 1
            return response
        }
        XCTAssertEqual(probes, 5)
    }
}
