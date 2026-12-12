import Foundation
import SuwopShell

@MainActor extension LibraryModel {
    var fixturePhoto: UnifiedPhoto? {
        guard let detail else { return nil }
        return UnifiedPhoto(assets: detail.members, presence: detail.presence)
    }

    func loadFixturePhoto(_ key: AssetKey? = nil) async throws -> UnifiedPhoto {
        guard let query else { throw CancellationError() }
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let cursor: Cursor? = if let key {
            try await query.viewerAnchor(.init(grouping: .all, key: key, spec: spec)).cursor
        } else {
            try await query.sections(.init(grouping: .all, limit: 1, spec: spec)).sections.first?.start
        }
        guard let cursor else { throw SuwopError("Fixture photo unavailable") }
        detail = try await query.photoDetail(.init(id: cursor.id))
        guard let fixturePhoto else { throw CancellationError() }
        return fixturePhoto
    }
}

@MainActor extension LibraryModel {
    func fixtureTile() async throws -> PhotoTile {
        guard let query else { throw CancellationError() }
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        guard let cursor = try await query.sections(.init(grouping: .all, limit: 1, spec: spec)).sections.first?.start,
              let tile = try await query.tiles(.init(ids: [cursor.id])).tiles.first else { throw CancellationError() }
        return tile
    }

    func fixtureRecord(_ key: AssetKey) async throws -> AssetReply {
        guard let query else { throw CancellationError() }
        return try await query.assetRecord(.init(key: key))
    }

    func ordinaryAccess(_ key: AssetKey) async throws -> Bool {
        guard let runtime else { throw CancellationError() }
        do {
            _ = try await runtime.ordinaryContentRevision(
                keys: [key],
                expectedRevision: nil,
                requiresPublishedKey: true
            )
            return true
        } catch is CancellationError { return false }
    }
}

@MainActor extension FixtureCatalog {
    static func scan(_ runtime: RustRuntime, snapshot: LibrarySnapshot) async throws {
        var requests = try await runtime.update(.object(LibraryModel.refreshEvent(requestPermission: false)))
        while !requests.isEmpty {
            let request = requests.removeFirst()
            guard request.effect["Io"]?.type == "appleScan" else { throw CancellationError() }
            requests += try await runtime.resolve(request, value: .from(snapshot), error: nil)
        }
        if try await runtime.view().error != nil {
            throw SuwopError("Fixture scan failed")
        }
    }

    static func sample(root: URL) async throws -> LibraryModel {
        let runtime = try RustRuntime(root: root)
        _ = try await runtime.update(.object(["type": .string("initialize"), "scope": .string("test")]))
        let value = try Wire.decoder().decode(JSONValue.self, from: Data(InteractiveSemanticHost.failedPhoto.utf8))
        let snapshot = try value["snapshots"].decode([LibrarySnapshot].self)[0]
        try await scan(runtime, snapshot: snapshot)
        let model = LibraryModel(runtime: runtime) { _ in throw CancellationError() }
        try await model.publish(runtime.snapshot())
        return model
    }
}
