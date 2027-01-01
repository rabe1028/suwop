import Foundation
@testable import SuwopShell
import Testing

/// A scanned catalog whose protection goes through the same commands as the app.
struct InsightLibrary {
    private static let scene = "11111111-1111-4111-8111-111111111111"
    private static let challenge = "22222222-2222-4222-8222-222222222222"
    let store: LocalStore
    let query: LibraryQuery
    private let root = testCatalogRoot()
    private let runtime: RustRuntime

    init(photos: [String], hidden: Set<String> = []) async throws {
        store = try LocalStore(root: root)
        runtime = try RustRuntime(root: root)
        query = try await runtime.query
        try await runtime.initializeCatalog("test")
        let assets = photos.map { id in
            StoredAsset(
                appleVisibility: hidden.contains(id) ? .hidden : .visible,
                key: AssetKey(provider: .apple, scope: "test", assetID: id),
                name: id + ".jpg",
                revision: "1"
            )
        }
        try await run(["type": .string("refresh"), "permission": .bool(false), "now": .number(1)], assets: assets)
    }

    func protect(_ id: String) async throws {
        try await run([
            "type": .string("sceneChanged"), "subsystem": .string("protected"),
            "sceneID": .string(Self.scene), "phase": .string("active"),
        ])
        try await run([
            "type": .string("beginProtectedAccess"), "challengeID": .string(Self.challenge),
            "sceneID": .string(Self.scene), "purpose": .string(ProtectedPurpose.protect.rawValue),
        ])
        try await run([
            "type": .string("protectPhotos"),
            "keys": .from([AssetKey(provider: .apple, scope: "test", assetID: id)]),
            "operationID": .string("33333333-3333-4333-8333-333333333333"),
            "grantID": .string(Self.challenge),
        ])
    }

    func result(_ outcome: InsightOutcome, for asset: StoredAsset) -> InsightResult {
        InsightResult(key: asset.key, outcome: outcome, revision: asset.revision)
    }

    func found(as label: SceneLabel) async throws -> [String] {
        let spec = BrowserOptions(conditions: PhotoConditions(labels: [label]), filter: .all, query: "", sort: .newest)
        let sections = try await query.sections(.init(grouping: .all, limit: 1, spec: spec))
        guard let anchor = sections.sections.first?.start else { return [] }
        let page = try await query.page(.init(anchor: anchor, grouping: .all, limit: 100, skip: 0, spec: spec))
        return page.tiles.map(\.preview.key.assetID)
    }

    func hasText(_ id: String) async throws -> Bool {
        let tile = try #require(await query.gallery().first { $0.preview.key.assetID == id })
        let copy = try #require(await query.photoDetail(.init(id: tile.id)).copies.first)
        guard let hasText = copy.hasRecognizedText else { throw SuwopError("The photo was not read") }
        return hasText
    }

    func remove() {
        try? FileManager.default.removeItem(at: root)
    }

    private func run(_ event: [String: JSONValue], assets: [StoredAsset] = []) async throws {
        var requests = try await runtime.update(.object(event))
        while !requests.isEmpty {
            let request = requests.removeFirst()
            let operation = try #require(request.effect["Io"])
            let value: JSONValue
            switch operation.type {
            case "appleScanOpen":
                value = try .from(LibrarySnapshot(provider: .apple, scope: "test", assets: assets, access: .full))
            case "authenticateProtected":
                let challenge = try #require(operation.data?["challenge"]).decode(ProtectedChallenge.self)
                value = try .from(ProtectedAuthResult(
                    challengeID: challenge.challengeID,
                    outcome: .success,
                    sceneID: challenge.sceneID,
                    scope: challenge.scope
                ))
            default: value = .null
            }
            requests += try await runtime.resolve(id: request.id, value: value, error: nil)
        }
        #expect(try await runtime.view().error == nil)
    }
}
