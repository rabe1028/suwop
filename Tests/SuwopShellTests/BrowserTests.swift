import Foundation
import SuwopShell
import Testing

@Test func browserIdentityAndFavoriteCountsMatchTheRustView() throws {
    let bridge = try CoreBridge()
    let key = AssetKey(provider: .apple, scope: "fixture", assetID: "photo")
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: key,
        name: "SUMMER.JPG",
        revision: "1",
        resources: [PhotoResource(id: "original", name: "SUMMER.JPG", role: .image)],
        isFavorite: true
    )
    let state = SavedLibrary(
        appleScope: "fixture",
        schemaVersion: 12,
        snapshots: [LibrarySnapshot(provider: .apple, scope: "fixture", assets: [asset], access: .full)]
    )
    let effects = try bridge.call(0, input: .object(["type": .string("initialize"), "scope": .string("fixture")]))
        .decode([EffectRequest].self)
    let read = try #require(effects.first)
    let next = try bridge.call(
        1,
        input: .object(["id": .number(Double(read.id)), "response": .object(["value": .from(state), "error": .null])])
    ).decode([EffectRequest].self)
    let persist = try #require(next.first)
    _ = try bridge.call(
        1,
        input: .object(["id": .number(Double(persist.id)), "response": .object(["value": .null, "error": .null])])
    )
    #expect(try bridge.call(2).decode(ViewModel.self).photos.isEmpty)
    let scan = try #require(bridge.call(0, input: .object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(1),
    ])).decode([EffectRequest].self).first)
    let snapshot = LibrarySnapshot(provider: .apple, scope: "fixture", assets: [asset], access: .full)
    let scanned = try finishFixtureAppleScan(scan, snapshot: snapshot) { request, value in
        try bridge.call(1, input: .object([
            "id": .number(Double(request.id)), "response": .object(["value": value, "error": .null]),
        ])).decode([EffectRequest].self)
    }
    _ = try bridge.call(1, input: .object([
        "id": .number(Double(scanned.id)), "response": .object(["value": .null, "error": .null]),
    ]))
    let options = BrowserOptions(filter: .favorites, query: "summer", sort: .newest)
    _ = try bridge.call(0, input: .object(["type": .string("browse"), "options": .from(options)]))
    let view = try bridge.call(2).decode(ViewModel.self)
    #expect(view.browser.photoIDs == view.photos.map(\.id))
    #expect(view.browser.favorites == 1)
    #expect(view.browser.photoIDs == [key.id])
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
