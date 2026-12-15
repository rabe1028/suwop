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

@Test func selectionAndViewerFollowCatalogChanges() async throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    try bridge.initializeCatalog("fixture")
    func scan(_ ids: [String]) throws {
        let assets = ids.map { id in
            StoredAsset(
                appleVisibility: .visible,
                key: .init(provider: .apple, scope: "fixture", assetID: id),
                name: id,
                capturedAt: Date(timeIntervalSince1970: 100),
                revision: "1",
                resources: [.init(id: id, name: id, role: .image)]
            )
        }
        let request = try #require(bridge.call(0, input: .object([
            "type": .string("refresh"), "permission": .bool(false), "now": .number(1),
        ])).decode([EffectRequest].self).first)
        let snapshot = LibrarySnapshot(provider: .apple, scope: "fixture", assets: assets, access: .full)
        try finishFixtureAppleScan(request, snapshot: snapshot) { request, value in
            try bridge.call(1, input: .object([
                "id": .number(Double(request.id)), "response": .object(["value": value, "error": .null]),
            ])).decode([EffectRequest].self)
        }
    }
    try scan(["a", "b"])
    let revision = try bridge.call(2).decode(ShellView.self).privateContentRevision
    try scan(["a", "b", "c"])
    #expect(try bridge.call(2).decode(ShellView.self).privateContentRevision == revision)
    let tiles = try await bridge.query.gallery()
    try #require(tiles.count == 3)
    #expect(tiles.map(\.id) == tiles.map(\.id).sorted(by: >))
    let point = tiles[1].cursor
    _ = try bridge.call(0, input: .object([
        "type": .string("changeSelection"),
        "change": .object([
            "type": .string("select"), "ids": .from([point.id]), "selected": .bool(true),
        ]),
    ]))
    let selected = try await bridge.query.selectionSummary()
    #expect(selected.photos == 1 && selected.assets == 1)
    #expect(selected.actions.contains(.clear))
    _ = try bridge.call(0, input: .object(["type": .string("clearGallerySelection")]))
    #expect(try await bridge.query.selectionSummary().photos == 0)
    try scan([tiles[0].preview.key.assetID, tiles[2].preview.key.assetID])
    let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
    #expect(try bridge.call(2).decode(ShellView.self).privateContentRevision != revision)
    let next = try await bridge.query.successor(of: point, spec: spec)
    #expect(next?.preview.key == tiles[2].preview.key)
}

@Test func provisionalAppleGalleryFollowsCurrentAccess() async throws {
    let runtime = try RustRuntime(root: testCatalogRoot())
    try await runtime.initializeCatalog("fixture")
    let key = AssetKey(provider: .apple, scope: "fixture", assetID: "preview")
    let asset = StoredAsset(appleVisibility: .visible, key: key, name: "preview.jpg", revision: "1")
    let listing = LibrarySnapshot(provider: .apple, scope: key.scope, assets: [asset], access: .full)
    let requests = try await runtime.update(.object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(1),
    ]))
    let scan = try #require(requests.first)
    guard case var .object(fields) = try JSONValue.from(listing) else { throw CancellationError() }
    fields["scan"] = .string("cursor")
    let next = try await runtime.resolve(scan, value: .object(fields), error: nil)
    let full = try #require(next.first)
    let query = try await runtime.query
    #expect(try await query.gallery().map(\.preview.key) == [key])
    _ = try await runtime.ordinaryContentRevision(keys: [key], expectedRevision: nil, requiresPublishedKey: true)
    _ = try await runtime.update(.object(["type": .string("appleChanged")]))
    #expect(try await query.gallery().isEmpty)
    await #expect(throws: CancellationError.self) {
        _ = try await runtime.ordinaryContentRevision(keys: [key], expectedRevision: nil, requiresPublishedKey: true)
    }
    let closed = try await runtime.resolve(
        full,
        value: .object(["assets": .array([]), "done": .bool(true)]),
        error: nil
    )
    let close = try #require(closed.first)
    #expect(close.effect["Io"]?.type == "appleScanClose")
    _ = try await runtime.resolve(close, value: .null, error: nil)
    #expect(try await query.gallery().isEmpty)
}
