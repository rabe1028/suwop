import Foundation
import SuwopShell
import Testing

private struct PreviewFixture {
    let runtime: RustRuntime
    let first: AssetKey
    let second: AssetKey
}

private func previewRuntime() async throws -> PreviewFixture {
    let runtime = try RustRuntime(root: testCatalogRoot())
    let first = AssetKey(provider: .apple, scope: "fixture", assetID: "first")
    let second = AssetKey(provider: .apple, scope: "fixture", assetID: "second")
    let assets = [first, second].enumerated().map { index, key in
        StoredAsset(
            appleVisibility: .visible,
            key: key,
            name: "photo.jpg",
            capturedAt: Date(timeIntervalSince1970: Double(index + 1)),
            revision: "1",
            resources: [
                PhotoResource(
                    id: "original", name: "photo.jpg", role: .image, sha1: String(repeating: "a", count: 40), bytes: 12
                ),
            ],
            isFavorite: false
        )
    }
    try await runtime.initializeCatalog("fixture")
    let scan = try #require(await runtime.update(.object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(1),
    ])).first)
    let snapshot = LibrarySnapshot(provider: .apple, scope: "fixture", assets: assets, access: .limited)
    let fullScan = try #require(await runtime.resolve(
        id: scan.id, value: fixtureAppleScanPreview(snapshot), error: nil
    ).first)
    let refreshed = try await runtime.resolve(
        id: fullScan.id,
        value: .from(snapshot),
        error: nil
    )
    #expect(refreshed.isEmpty)
    return PreviewFixture(runtime: runtime, first: first, second: second)
}

@Test func copySelectionAndFreshCacheIdentityTraverseTheRealRustABI() async throws {
    let fixture = try await previewRuntime()
    let runtime = fixture.runtime
    let first = fixture.first
    let second = fixture.second
    let initial = try await runtime.snapshot()
    let query = try await runtime.query
    let photo = try query.singleDetail()
    #expect(photo.previewChoices.first(where: \.selected)?.key == first)
    let selected = try await runtime.choosePreview(anchor: first, key: second)
    #expect(selected.revision > initial.revision)
    let selectedChoice = try query.singleDetail().previewChoices.first(where: \.selected)
    let choice = try #require(selectedChoice)
    #expect(choice.key == second && choice.disabledReason == nil)
    #expect(choice.capturedAt == Date(timeIntervalSince1970: 2))
    let initialSelection = photo.previewChoices.first(where: \.selected)
    let initialChoice = try #require(initialSelection)
    #expect(choice.cacheId != initialChoice.cacheId)
    #expect(try !selected.view.busy && !query.hasReceipts())
    let invalid = try await runtime.choosePreview(
        anchor: first, key: AssetKey(provider: .apple, scope: "fixture", assetID: "missing")
    )
    #expect(invalid.view.error != nil)
    #expect(try query.singleDetail().previewChoices.first(where: \.selected)?.key == second)
    let recovered = try await runtime.choosePreview(anchor: first, key: first)
    #expect(recovered.view.error == nil)
    #expect(try query.singleDetail().previewChoices.first(where: \.selected)?.key == first)
}

@Test func actualServerVersionsSelectTheEditedPreviewQueryAcrossABI() throws {
    for version in [
        Version(major: 2, minor: 0, patch: 0),
        Version(major: 2, minor: 6, patch: 0),
        Version(major: 3, minor: 2, patch: 4),
    ] {
        let scope = "https://photos.example/proxy/api#22222222-2222-4222-8222-222222222222"
        let request = try CoreBridge.utility(7, input: .object([
            "address": .string("https://photos.example/proxy/api"),
            "key": .string("fixture"),
            "assetKey": .from(AssetKey(
                provider: .immich, scope: scope, assetID: "11111111-1111-4111-8111-111111111111"
            )),
            "expectedScope": .string(scope),
            "identity": .from(HttpResponse(
                body: .object(["id": .string("22222222-2222-4222-8222-222222222222")]), status: 200
            )),
            "preview": .bool(true),
            "version": .from(version),
        ])).decode(HttpRequest.self)
        #expect(request.url.contains("/proxy/api/assets/"))
        #expect(request.url.contains("size=preview"))
        #expect(request.url.contains("edited=true") == (version.major == 3 || version.minor >= 6))
        #expect(request.method == "GET")
    }
}
