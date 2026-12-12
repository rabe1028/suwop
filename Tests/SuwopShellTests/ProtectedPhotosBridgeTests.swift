import Foundation
import SuwopShell
import Testing

@MainActor private final class ProtectedBridgeEffects {
    static let scene = "11111111-1111-4111-8111-111111111111"
    static let challenge = "22222222-2222-4222-8222-222222222222"
    var outcome: ProtectedAuthOutcome = .success
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "protected-abi", assetID: "PRIVATE-physical-id"),
        name: "PRIVATE-ABI.JPG",
        revision: "PRIVATE-original-revision",
        resources: [PhotoResource(id: "original", name: "PRIVATE-resource.JPG", role: .image)],
        latitude: 37.12345,
        longitude: 139.12345
    )

    func run(_ runtime: RustRuntime, _ event: [String: JSONValue]) async throws {
        var requests = try await runtime.update(.object(event))
        while !requests.isEmpty {
            let request = requests.removeFirst()
            let operation = try #require(request.effect["Io"])
            let value: JSONValue
            switch operation.type {
            case "appleScan":
                let snapshot = LibrarySnapshot(provider: .apple, scope: asset.key.scope, assets: [asset], access: .full)
                if let limit = try (operation.data ?? .null)["previewLimit"].decode(Int?.self) {
                    value = try fixtureAppleScanPreview(snapshot, limit: limit)
                } else {
                    value = try .from(snapshot)
                }
            case "releaseAllStagedImages", "releaseStagedImage": value = .null
            case "authenticateProtected":
                let challenge = try #require(operation.data?["challenge"]).decode(ProtectedChallenge.self)
                #expect(challenge.sceneID == Self.scene)
                value = try .from(ProtectedAuthResult(
                    challengeID: challenge.challengeID,
                    outcome: outcome,
                    sceneID: challenge.sceneID,
                    scope: challenge.scope
                ))
            default: throw SuwopError("Unexpected protected ABI effect: \(operation.type)")
            }
            requests += try await runtime.resolve(id: request.id, value: value, error: nil)
        }
    }

    func ready(_ runtime: RustRuntime) async throws {
        try await run(runtime, ["type": .string("initialize"), "scope": .string(asset.key.scope)])
        try await run(runtime, ["type": .string("refresh"), "permission": .bool(false), "now": .number(1)])
        try await run(runtime, [
            "type": .string("sceneChanged"), "subsystem": .string("protected"), "sceneID": .string(Self.scene),
            "phase": .string("active"),
        ])
    }

    func protect(_ root: URL) async throws -> PhotoTile {
        let runtime = try RustRuntime(root: root)
        try await ready(runtime)
        let query = try await runtime.query
        let spec = BrowserOptions(filter: .all, query: "PRIVATE", sort: .newest)
        let sections = try await query.sections(.init(grouping: .all, limit: 1, spec: spec))
        let cursor = try #require(sections.sections.first?.start)
        let page = try await query.page(.init(anchor: cursor, grouping: .all, limit: 10, skip: 0, spec: spec))
        let tile = try #require(page.tiles.first)
        let detail = try await query.photoDetail(.init(id: tile.id))
        #expect(detail.members.first?.key == asset.key)
        try executeFixtureSQL(root, #"""
        INSERT INTO models VALUES('fixture','{"dimensions":2}',1,1);
        INSERT INTO generations VALUES(1,'fixture','{}',100,'ready',NULL);
        INSERT INTO shards VALUES(1,1,'ready');
        INSERT INTO jobs SELECT pk,1,analysis_id,revision,'done',1,NULL FROM asset WHERE analysis_id IS NOT NULL;
        INSERT INTO index_vectors SELECT id,1,1.0,X'0100' FROM jobs WHERE generation=1;
        """#)
        let hits = try await query.semanticHits(.init(limit: 10, modelKey: "fixture", vector: [1, 0]))
        #expect(hits.map(\.asset) == [asset.key])
        try await authenticate(runtime, purpose: .protect)
        try await run(runtime, [
            "type": .string("protectPhotos"), "keys": .from([asset.key]),
            "operationID": .string("33333333-3333-4333-8333-333333333333"),
            "grantID": .string(Self.challenge),
        ])
        try await expectHidden(query, tile)
        return tile
    }

    func expectHidden(_ query: LibraryQuery, _ tile: PhotoTile) async throws {
        for text in ["", "PRIVATE"] {
            let spec = BrowserOptions(filter: .all, query: text, sort: .newest)
            let page = try await query.page(.init(anchor: tile.cursor, grouping: .all, limit: 10, skip: 0, spec: spec))
            #expect(page.tiles.isEmpty)
        }
        let tiles = try await query.tiles(.init(ids: [tile.id]))
        #expect(tiles.tiles.isEmpty)
        let hits = try await query.semanticHits(.init(limit: 10, modelKey: "fixture", vector: [1, 0]))
        #expect(hits.isEmpty)
        let record = try await query.assetRecord(.init(key: asset.key))
        #expect(record.asset == nil)
        await #expect(throws: SuwopError.self) {
            try await query.photoDetail(.init(id: tile.id))
        }
    }

    func authenticate(_ runtime: RustRuntime, purpose: ProtectedPurpose) async throws {
        try await run(runtime, [
            "type": .string("beginProtectedAccess"), "challengeID": .string(Self.challenge),
            "sceneID": .string(Self.scene), "purpose": .string(purpose.rawValue),
        ])
    }
}

@Test @MainActor func protectedMembershipAndGrantRemainSeparatedAcrossActualRustABI() async throws {
    let root = testCatalogRoot()
    defer { try? FileManager.default.removeItem(at: root) }
    let effects = ProtectedBridgeEffects()
    let tile = try await effects.protect(root)
    let runtime = try RustRuntime(root: root)
    try await effects.ready(runtime)
    let query = try await runtime.query
    try await effects.expectHidden(query, tile)
    let locked = try await runtime.view()
    let serialized = try JSONEncoder().encode(locked)
    #expect(!(String(data: serialized, encoding: .utf8) ?? "").contains("PRIVATE"))
    #expect(locked.protectedView.state == .locked && locked.protectedView.entries == nil)
    try await effects.authenticate(runtime, purpose: .view)
    let open = try await runtime.view()
    #expect(open.protectedView.state == .open && open.protectedView.sceneID == ProtectedBridgeEffects.scene)
    #expect(open.protectedView.entries?.first?.asset?.name == effects.asset.name)
    try await effects.expectHidden(query, tile)
    let ordinary = try await runtime.update(.object([
        "type": .string("share"), "keys": .from([effects.asset.key]), "id": .string("ordinary"),
    ]))
    #expect(ordinary.isEmpty)
    try await effects.run(runtime, ["type": .string("lockProtectedAccess")])
    let closed = try await runtime.view()
    #expect(closed.protectedView.entries == nil && closed.protectedView.image == nil)
    try await effects.expectHidden(query, tile)
}

@Test @MainActor func failedOSAuthenticationCannotCreateProtectedMembershipAcrossABI() async throws {
    for outcome in [ProtectedAuthOutcome.cancelled, .unavailable, .failed] {
        let runtime = try RustRuntime(root: testCatalogRoot())
        let effects = ProtectedBridgeEffects()
        effects.outcome = outcome
        try await effects.ready(runtime)
        try await effects.authenticate(runtime, purpose: .protect)
        try await effects.run(runtime, [
            "type": .string("protectPhotos"), "keys": .from([effects.asset.key]),
            "operationID": .string("33333333-3333-4333-8333-333333333333"),
            "grantID": .string(ProtectedBridgeEffects.challenge),
        ])
        let view = try await runtime.view()
        let record = try await runtime.query.assetRecord(.init(key: effects.asset.key))
        #expect(record.asset?.name == effects.asset.name && view.protectedView.state == .locked)
    }
}
