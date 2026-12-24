import SuwopShell
import Testing

private func indexBridge(_ local: String, verified: Bool) throws -> CoreBridge {
    let bridge = try CoreBridge(root: testCatalogRoot())
    try bridge.initializeCatalog()
    let resource = PhotoResource(
        id: "device-\(local)",
        name: "pair.jpg",
        role: .image,
        sha1: verified ? String(repeating: "a", count: 40) : nil,
        bytes: verified ? 200 : nil
    )
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "library", assetID: local),
        name: "pair.jpg",
        revision: local,
        resources: [resource],
        inventoryComplete: true
    )
    let refresh = try bridge.call(0, input: .object([
        "type": .string("refresh"), "permission": .bool(false), "now": .number(10),
    ])).decode([EffectRequest].self)
    let snapshot = LibrarySnapshot(provider: .apple, scope: "library", assets: [asset], access: .full)
    try finishFixtureAppleScan(#require(refresh.first), snapshot: snapshot) { request, value in
        try bridge.call(1, input: .object([
            "id": .number(Double(request.id)), "response": .object(["value": value, "error": .null]),
        ])).decode([EffectRequest].self)
    }
    return bridge
}

@Test func sharedIndexUsesBoundedABIAndNeverReexportsImportedEvidence() async throws {
    let mac = try indexBridge("mac", verified: true)
    let phone = try indexBridge("phone", verified: false)
    let page = try await mac.query.sharedIndexPage(after: 0)
    let stamp = try #require(page.rows.first?.stamp)
    let event: JSONValue = try .object([
        "type": .string("sharedIndex"), "clear": .bool(false),
        "rows": .from([IndexTicket(local: "phone", stamp: stamp)]),
    ])
    #expect(try phone.call(0, input: event).decode([EffectRequest].self).isEmpty)
    let received = try await phone.query.sharedIndexPage(after: 0)
    #expect(received.reused == 1)
    #expect(received.rows.isEmpty)
}
