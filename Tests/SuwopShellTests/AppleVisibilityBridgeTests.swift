import Foundation
import SuwopShell
import Testing

@Test func appleContentStaysPrivateUntilFreshVisibleScanAcrossABI() async throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    let original = StoredAsset(
        appleVisibility: .unknown,
        key: AssetKey(provider: .apple, scope: "library", assetID: "photo"),
        name: "private-original.jpg",
        capturedAt: Date(timeIntervalSince1970: 10),
        revision: "original-revision",
        resources: [PhotoResource(id: "original", name: "private-original.jpg", role: .image)],
        isFavorite: true
    )
    func update(_ event: [String: JSONValue]) throws -> EffectRequest {
        try #require(bridge.call(0, input: .object(event)).decode([EffectRequest].self).first)
    }
    func resolve(_ request: EffectRequest, value: JSONValue) throws -> [EffectRequest] {
        try bridge.call(1, input: .object([
            "id": .number(Double(request.id)),
            "response": .object(["value": value, "error": .null]),
        ])).decode([EffectRequest].self)
    }
    try bridge.initializeCatalog()
    let first = try update(["type": .string("refresh"), "permission": .bool(false), "now": .number(10)])
    let initial = LibrarySnapshot(provider: .apple, scope: "library", assets: [original], access: .full)
    try finishFixtureAppleScan(first, snapshot: initial, resolve: resolve)
    #expect(try await bridge.query.gallery().isEmpty)
    #expect(try bridge.query.ordinaryAsset(original.key) == nil)
    let serialized = try bridge.call(2).decode(ShellView.self)
    let json = try #require(String(bytes: Wire.encoder().encode(serialized), encoding: .utf8))
    #expect(!json.contains(original.name))

    var fresh = original
    fresh.appleVisibility = .visible
    let scan = try update(["type": .string("refresh"), "permission": .bool(false), "now": .number(20)])
    #expect(scan.effect["Io"]?.type == "appleScanOpen")
    let snapshot = LibrarySnapshot(provider: .apple, scope: "library", assets: [fresh], access: .limited)
    try finishFixtureAppleScan(scan, snapshot: snapshot, resolve: resolve)
    let visible = try #require(try bridge.query.ordinaryAsset(fresh.key))
    #expect(visible.appleVisibility == .visible)
    #expect(visible.name == fresh.name && visible.revision == fresh.revision)
    #expect(visible.resources.first?.name == fresh.name && visible.isFavorite)
    #expect(visible.capturedAt == fresh.capturedAt)
    #expect(try bridge.query.singleDetail().previewChoices.first(where: \.selected)?.key == fresh.key)
}
