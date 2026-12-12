import Foundation
import SuwopShell
import Testing

@Test func initializeAndResolveAcrossNativeABI() throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    let event: JSONValue = .object(["type": .string("initialize"), "scope": .string("test-library")])
    let requests = try bridge.call(0, input: event).decode([EffectRequest].self)
    #expect(requests.isEmpty)
    let view = try bridge.call(2).decode(ShellView.self)
    #expect(view.schemaVersion == 12)
    #expect(view.libraryReadiness == .ready)
    #expect(view.contentChangeIndependentProviders == [.immich])
    #expect(view.appleScope == "test-library")
    #expect(!view.busy)
}

@Test func invalidBridgeEventProducesRecoverableError() throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    #expect(throws: SuwopError.self) { try bridge.call(0, input: .string("invalid")) }
    let view = try bridge.call(2).decode(ShellView.self)
    #expect(view.schemaVersion == 0)
    #expect(view.libraryReadiness == .notReady)
}

@Test func rustRejectsCrossOriginRedirect() throws {
    let result = try CoreBridge.utility(6, input: .object([
        "first": .string("https://photos.example/api/assets"),
        "second": .string("http://photos.example/api/assets"),
    ])).decode(Bool.self)
    #expect(!result)
}

@Test func cancelledHashNeverOpensTheFile() throws {
    let request = try FileHashRequest()
    request.cancel()
    let missing = URL(fileURLWithPath: "/suwop/nonexistent-original")
    #expect(throws: CancellationError.self) { try request.read(missing) }
    #expect(throws: CancellationError.self) { try request.readAmazon(missing) }
}

@Test(arguments: [false, true])
func shellFailureDiscriminatorControlsApplePreviewRetry(cancelled: Bool) async throws {
    let runtime = try RustRuntime(root: testCatalogRoot())
    try await runtime.initializeCatalog("fixture")
    let preview = try #require(await runtime.update(.object([
        "type": .string("refresh"), "permission": .bool(true), "now": .number(1),
    ])).first)
    #expect(preview.effect["Io"]?.type == "appleScan")
    let next = try await runtime.resolve(
        id: preview.id, value: nil, error: cancelled ? .cancelled : .failed("cancelled")
    )
    #expect(next.first?.effect["Io"]?.type == (cancelled ? nil : "appleScan"))
}

@Test func nativeCatalogReplyCanExceedNetworkBudgetAcrossABI() throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    try bridge.initializeCatalog("large-catalog")
    let event: JSONValue = .object(["type": .string("refresh"), "permission": .bool(false), "now": .number(0)])
    let first = try #require(bridge.call(0, input: event).decode([EffectRequest].self).first)
    let scan = LibrarySnapshot(provider: .apple, scope: "large-catalog", access: .full)
    let large = String(repeating: "x", count: 16 * 1024 * 1024)
    try finishFixtureAppleScan(first, snapshot: scan) { request, value in
        guard case var .object(fields) = value else { throw SuwopError("Expected a scan") }
        fields["futureMetadata"] = .string(large)
        return try bridge.call(1, input: .object([
            "id": .number(Double(request.id)), "response": .object(["value": .object(fields), "error": .null]),
        ])).decode([EffectRequest].self)
    }
    let view = try bridge.call(2).decode(ShellView.self)
    #expect(view.schemaVersion == 12)
    #expect(view.libraryReadiness == .ready)
    #expect(!view.busy)
}

@Test func oversizedNetworkReplyCompletesPendingWorkflowWithError() async throws {
    let runtime = try RustRuntime(root: testCatalogRoot())
    try await runtime.initializeCatalog("network-budget")
    let effects = try await runtime.update(.object([
        "type": .string("configure"), "address": .string("https://photos.example"),
        "key": .string("test-key"), "allowHTTP": .bool(false), "id": .string("credential"), "now": .number(0),
    ]))
    let request = try #require(effects.first)
    #expect(request.effect["Io"]?.type == "http")
    _ = try await runtime.resolve(
        id: request.id,
        value: .string(String(repeating: "x", count: 16 * 1024 * 1024)),
        error: nil
    )
    let view = try await runtime.view()
    #expect(!view.busy)
    #expect(view.error?.contains("上限") == true)
    #expect(view.connection == nil)
}
