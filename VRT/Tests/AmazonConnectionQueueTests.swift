import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor private final class AmazonConnectionQueueEffects {
    var firstScan: CheckedContinuation<Void, Never>?
    var credentialIDs: [String] = []
    private var held = false

    func execute(_ operation: ShellOperation) async throws -> JSONValue {
        let data = operation.data ?? .null
        switch operation.type {
        case "appleScanOpen":
            if !held {
                held = true
                await withCheckedContinuation { firstScan = $0 }
            }
            return try .from(LibrarySnapshot(provider: .apple, scope: "fixture", assets: [], access: .full))
        case "amazonHttp":
            let request = try data["request"].decode(AmazonRequest.self)
            credentialIDs.append(request.credentialID)
            let body: JSONValue = request.http.url.contains("/search?")
                ? .object(["count": .number(0), "data": .array([])])
                : .object(["data": .array([.object(["id": .string("root"), "ownerId": .string("owner")])])])
            return try .from(AmazonResponse(body: body, location: nil, path: nil, status: 200))
        default: throw SuwopError("Unexpected queue fixture effect: \(operation.type)")
        }
    }
}

final class AmazonConnectionQueueTests: XCTestCase {
    @MainActor func testLoginCompletionWaitsForTheActiveWorkflowInsteadOfDiscardingTheCredentialReference(
    ) async throws {
        let effects = AmazonConnectionQueueEffects()
        let root = FixtureCatalog.directory()
        let runtime = try RustRuntime(root: root)
        let model = LibraryModel(runtime: runtime) { try await effects.execute($0) }
        model.send(["type": .string("initialize"), "scope": .string("fixture")])
        try await waitUntil { !model.isBusy && model.libraryReady }
        model.refresh()
        try await waitUntil { effects.firstScan != nil }
        model.configureAmazon("opaque-fixture-credential")
        XCTAssertEqual(model.pendingConnectionEvents.count, 1)
        XCTAssertEqual(try model.pendingConnectionEvents.first?["type"]?.decode(String.self), "addAmazonConnection")
        XCTAssertEqual(
            try model.pendingConnectionEvents.first?["credential_id"]?.decode(String.self),
            "opaque-fixture-credential"
        )
        XCTAssertTrue(effects.credentialIDs.isEmpty)
        effects.firstScan?.resume()
        effects.firstScan = nil
        try await waitUntil { !model.isBusy && model.view?.amazonConnection != nil }
        XCTAssertTrue(model.pendingConnectionEvents.isEmpty)
        let reopened = try RustRuntime(root: root)
        _ = try await reopened.update(.object(["type": .string("initialize"), "scope": .string("fixture")]))
        let saved = try await reopened.view()
        XCTAssertEqual(saved.amazonConnection?.credentialID, "opaque-fixture-credential")
        XCTAssertEqual(saved.amazonConnection?.scope, "amazon.co.jp|owner")
        XCTAssertEqual(saved.amazonConnections.map(\.credentialID), ["opaque-fixture-credential"])
        XCTAssertTrue(effects.credentialIDs.allSatisfy { $0 == "opaque-fixture-credential" })
        XCTAssertNil(model.errorMessage)
    }

    @MainActor private func waitUntil(_ condition: @MainActor () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(10)
        while !condition() {
            guard Date() < deadline else { throw SuwopError("Connection queue fixture timed out.") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}
