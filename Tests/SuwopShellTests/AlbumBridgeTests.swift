import SuwopShell
import Testing

@Test func albumDeletionTraversesNativeABIWithoutDeletingPhotos() async throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    let key = AlbumKey(provider: .apple, scope: "library", albumID: "album")
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "library", assetID: "photo"),
        name: "photo.jpg",
        revision: "1",
        resources: []
    )
    let album = StoredAlbum(
        key: key,
        members: [asset.key],
        permissions: AlbumPermissions(add: true, delete: true, remove: true, rename: true),
        title: "旅行"
    )
    let snapshot = AlbumSnapshot(access: .full, albums: [album], provider: .apple, scope: "library")
    let library = LibrarySnapshot(provider: .apple, scope: "library", assets: [asset], access: .full)
    func resolve(_ request: EffectRequest, value: JSONValue) throws -> [EffectRequest] {
        try bridge.call(
            1,
            input: .object([
                "id": .number(Double(request.id)),
                "response": .object(["value": value, "error": .null]),
            ])
        ).decode([EffectRequest].self)
    }
    try bridge.initializeCatalog()
    let photoScan = try #require(bridge.call(0, input: .object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(0),
    ])).decode([EffectRequest].self).first)
    try finishFixtureAppleScan(photoScan, snapshot: library, resolve: resolve)
    let scan = try #require(bridge.call(
        0,
        input: .object(["type": .string("editAlbum"), "key": .from(key), "edit": .from(AlbumEdit(action: .delete))])
    ).decode([EffectRequest].self).first)
    #expect(scan.effect["Io"]?.type == "appleAlbums")
    let change = try #require(resolve(scan, value: .from(snapshot)).first)
    let operation = try #require(change.effect["Io"])
    #expect(operation.type == "appleAlbumEdit")
    let sentKey = try #require(operation.data)["key"].decode(AlbumKey.self)
    #expect(sentKey == key)
    #expect(try #require(operation.data)["edit"].decode(AlbumEdit.self).action == .delete)
    let verify = try #require(resolve(change, value: .null).first)
    #expect(verify.effect["Io"]?.type == "appleAlbums")
    let replies = try resolve(
        verify,
        value: .from(AlbumSnapshot(access: .full, provider: .apple, scope: "library"))
    )
    #expect(replies.isEmpty)
    let view = try bridge.call(2).decode(ShellView.self)
    #expect(view.error == nil)
    #expect(try await bridge.query.albums(.init(limit: 10)).isEmpty)
    #expect(try bridge.query.singleDetail().members.count == 1)
    #expect(try !bridge.query.hasReceipts())
}
