import Foundation
import SuwopShell
import Testing

@Test func browserIdentityAndFavoriteCountsMatchTheRustView() async throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    let key = AssetKey(provider: .apple, scope: "fixture", assetID: "photo")
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: key,
        name: "SUMMER.JPG",
        revision: "1",
        resources: [PhotoResource(id: "original", name: "SUMMER.JPG", role: .image)],
        isFavorite: true
    )
    try bridge.initializeCatalog("fixture")
    #expect(try await bridge.query.gallery().isEmpty)
    let scan = try #require(bridge.call(0, input: .object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(1),
    ])).decode([EffectRequest].self).first)
    let snapshot = LibrarySnapshot(provider: .apple, scope: "fixture", assets: [asset], access: .full)
    try finishFixtureAppleScan(scan, snapshot: snapshot) { request, value in
        try bridge.call(1, input: .object([
            "id": .number(Double(request.id)), "response": .object(["value": value, "error": .null]),
        ])).decode([EffectRequest].self)
    }
    let options = BrowserOptions(filter: .favorites, query: "summer", sort: .newest)
    let layout = try await bridge.query.layout(.init(grouping: .all, spec: options))
    let tiles = try await bridge.query.gallery("summer")
    #expect(layout.counts.favorites == 1 && layout.total == 1)
    #expect(tiles.map(\.preview.key) == [key])
    let anchor = try await bridge.query.viewerAnchor(.init(grouping: .all, key: key, spec: options))
    #expect(anchor.cursor?.id == tiles.first?.id)
}

@Test func previewRequestsUseTheHigherResolutionImmichVariant() throws {
    let scope = "https://photos.example/api#22222222-2222-4222-8222-222222222222"
    let request = try CoreBridge.utility(7, input: .object([
        "address": .string("https://photos.example/api"),
        "key": .string("fixture-key"),
        "assetKey": .from(AssetKey(
            provider: .immich, scope: scope, assetID: "11111111-1111-4111-8111-111111111111"
        )),
        "expectedScope": .string(scope),
        "identity": .from(HttpResponse(
            body: .object(["id": .string("22222222-2222-4222-8222-222222222222")]), status: 200
        )),
        "preview": .bool(true),
    ])).decode(HttpRequest.self)
    #expect(request.url.hasSuffix("/thumbnail?size=preview"))
    #expect(request.method == "GET")
}
