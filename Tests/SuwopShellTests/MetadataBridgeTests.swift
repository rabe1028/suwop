import Foundation
import SuwopShell
import Testing

@Test func metadataDatesTraverseTheRealABIAndMissingNativeResultsDisableChanges() throws {
    for saved in [true, false] {
        let bridge = try CoreBridge()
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
        let read = try update(["type": .string("initialize"), "scope": .string("library")])
        let initial = try #require(resolve(read, value: .from(SavedLibrary(appleScope: "library", schemaVersion: 11)))
            .first)
        _ = try resolve(initial, value: .null)
        let scan = try update(["type": .string("refresh"), "permission": .bool(false), "now": .number(0)])
        let snapshot = LibrarySnapshot(provider: .apple, scope: "library", assets: [asset], access: .full)
        let scanned = try finishFixtureAppleScan(scan, snapshot: snapshot, resolve: resolve)
        _ = try resolve(scanned, value: .null)
        let target = try #require(bridge.call(2).decode(ViewModel.self).metadataTargets.values.first?.first)
        #expect(target.disabledReason == nil)
        #expect(target.canRemoveLocation)
        let date = Date(timeIntervalSince1970: 1_730_615_400.125)
        let observe = try update([
            "type": .string("editMetadata"), "keys": .from(target.keys),
            "edit": .from(MetadataEdit.capturedAt(.init(local: "2024-11-03T15:30:00.125", zone: "Asia/Tokyo"))),
            "id": .string("00000000-0000-4000-8000-000000000001"),
        ])
        #expect(observe.effect["Io"]?.type == "appleMetadataObserve")
        let intent = try #require(resolve(observe, value: .from([asset])).first)
        #expect(intent.effect["Io"]?.type == "persist")
        let intentState = try #require(intent.effect["Io"]?.data).decode(SavedLibrary.self)
        #expect(intentState.metadataOperations.first?.outcome == .submittedUnknown)
        let recheck = try #require(resolve(intent, value: .null).first)
        #expect(recheck.effect["Io"]?.type == "appleMetadataObserve")
        let finalRead = try #require(resolve(recheck, value: .from([asset])).first)
        #expect(finalRead.effect["Io"]?.type == "appleMetadataObserve")
        let write = try #require(resolve(finalRead, value: .from([asset])).first)
        #expect(write.effect["Io"]?.type == "appleMetadataBatchVerified")
        let members = try #require(write.effect["Io"]?.data)["members"].decode([AppleMetadataMember].self)
        let member = try #require(members.first)
        #expect(member.before.revision == "before")
        #expect(member.change.action == .setCapturedAt)
        #expect(member.change.capturedAt == date)
        #expect(member.change.location == nil)
        asset.capturedAt = date
        asset.revision = "after"
        let replies = try resolve(write, value: .from(saved ? [asset] : []))
        if saved {
            let persist = try #require(replies.first)
            #expect(persist.effect["Io"]?.type == "persist")
            let canonical = try #require(persist.effect["Io"]?.data).decode(SavedLibrary.self)
            #expect(canonical.receipts.isEmpty)
            #expect(canonical.snapshots.first?.assets.first?.latitude == 1)
            #expect(canonical.snapshots.first?.assets.first?.longitude == 2)
            _ = try resolve(persist, value: .null)
        } else {
            #expect(replies.isEmpty)
        }
        let finished = try bridge.call(2).decode(ViewModel.self)
        #expect(!finished.busy)
        #expect(finished.state.receipts.isEmpty)
        #expect((finished.error == nil) == saved)
        #expect(finished.metadataOperations.first?.outcome == (saved ? .verifiedApplied : .submittedUnknown))
    }
}

@Test func retiredMetadataEventCannotReachTheCoreWorkflow() throws {
    let bridge = try CoreBridge()
    #expect(throws: SuwopError.self) {
        _ = try bridge.call(0, input: .object([
            "type": .string("setMetadata"),
            "keys": .array([]),
            "input": .object(["action": .string("removeLocation")]),
        ]))
    }
}
