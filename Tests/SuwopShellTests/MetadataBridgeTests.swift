import Foundation
import SQLite3
import SuwopShell
import Testing

@Test func metadataDatesTraverseTheRealABIAndMissingNativeResultsDisableChanges() async throws {
    for saved in [true, false] {
        let root = testCatalogRoot()
        defer { try? FileManager.default.removeItem(at: root) }
        let bridge = try CoreBridge(root: root)
        var asset = StoredAsset(
            appleVisibility: .visible,
            key: AssetKey(provider: .apple, scope: "library", assetID: "photo"),
            name: "photo.jpg",
            capturedAt: Date(timeIntervalSince1970: 10),
            revision: "before",
            resources: [PhotoResource(id: "0", name: "photo.jpg", role: .image)],
            latitude: 1,
            longitude: 2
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
        let scan = try update(["type": .string("refresh"), "permission": .bool(false), "now": .number(0)])
        let snapshot = LibrarySnapshot(provider: .apple, scope: "library", assets: [asset], access: .full)
        try finishFixtureAppleScan(scan, snapshot: snapshot, resolve: resolve)
        let tiles = try await bridge.query.gallery()
        let tile = try #require(tiles.first)
        let detail = try await bridge.query.photoDetail(.init(id: tile.id))
        let target = try #require(detail.metadataTargets.first)
        #expect(target.disabledReason == nil)
        #expect(target.canRemoveLocation)
        let date = Date(timeIntervalSince1970: 1_730_615_400.125)
        let observe = try update([
            "type": .string("editMetadata"), "keys": .from(target.keys),
            "edit": .from(MetadataEdit.capturedAt(.init(local: "2024-11-03T15:30:00.125", zone: "Asia/Tokyo"))),
            "id": .string("00000000-0000-4000-8000-000000000001"),
        ])
        #expect(observe.effect["Io"]?.type == "appleMetadataObserve")
        let recheck = try #require(resolve(observe, value: .from([AppleDescription(asset: asset)])).first)
        #expect(try await bridge.query.journalPage(.init(family: .metadata, limit: 10)).isEmpty)
        let intent = try durableMetadata(root)
        #expect(intent.outcome == .submittedUnknown)
        #expect(recheck.effect["Io"]?.type == "appleMetadataObserve")
        let finalRead = try #require(resolve(recheck, value: .from([AppleDescription(asset: asset)])).first)
        #expect(finalRead.effect["Io"]?.type == "appleMetadataObserve")
        let write = try #require(resolve(finalRead, value: .from([AppleDescription(asset: asset)])).first)
        #expect(write.effect["Io"]?.type == "appleMetadataBatchVerified")
        let members = try #require(write.effect["Io"]?.data)["members"].decode([AppleMetadataMember].self)
        let member = try #require(members.first)
        #expect(member.before.revision == "before")
        #expect(member.change.action == .setCapturedAt)
        #expect(member.change.capturedAt == date)
        #expect(member.change.location == nil)
        asset.capturedAt = date
        asset.revision = "after"
        let replies = try resolve(write, value: .from(saved ? [AppleDescription(asset: asset)] : []))
        #expect(replies.isEmpty)
        if saved {
            let canonical = try await bridge.query.assetRecord(.init(key: asset.key))
            #expect(canonical.asset?.latitude == 1)
            #expect(canonical.asset?.longitude == 2)
        }
        let finished = try bridge.call(2).decode(ShellView.self)
        #expect(!finished.busy)
        #expect(try await bridge.query.receipts(.init(limit: 1)).isEmpty)
        #expect((finished.error == nil) == saved)
        let history = try await bridge.query.journalPage(.init(family: .metadata, limit: 10))
        guard case let .metadata(row) = history.first?.record else { throw SuwopError("Missing metadata result") }
        #expect(row.outcome == (saved ? .verifiedApplied : .submittedUnknown))
    }
}

@Test func retiredMetadataEventCannotReachTheCoreWorkflow() throws {
    let bridge = try CoreBridge(root: testCatalogRoot())
    #expect(throws: SuwopError.self) {
        _ = try bridge.call(0, input: .object([
            "type": .string("setMetadata"),
            "keys": .array([]),
            "input": .object(["action": .string("removeLocation")]),
        ]))
    }
}

private func durableMetadata(_ root: URL) throws -> MetadataRecord {
    var db: OpaquePointer?
    var statement: OpaquePointer?
    defer {
        sqlite3_finalize(statement)
        sqlite3_close(db)
    }
    let path = root.appendingPathComponent("catalog.sqlite3").path
    let sql = "SELECT body FROM journal WHERE id = '00000000-0000-4000-8000-000000000001'"
    guard sqlite3_open_v2(path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK,
          sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK,
          sqlite3_step(statement) == SQLITE_ROW,
          let body = sqlite3_column_text(statement, 0)
    else { throw SuwopError("Missing metadata intent") }
    return try Wire.decoder().decode(MetadataRecord.self, from: Data(String(cString: body).utf8))
}
