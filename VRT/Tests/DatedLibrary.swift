import Foundation
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor struct DatedLibrary {
    static let newest = Date(timeIntervalSince1970: 1_767_225_600)
    let model: LibraryModel
    let root = FixtureCatalog.directory()
    private let runtime: RustRuntime

    init(_ photos: [Int], favorites: Set<Int> = [], facts: [Int: AssetMetadata] = [:]) async throws {
        runtime = try RustRuntime(root: root)
        _ = try await runtime.update(.object(["type": .string("initialize"), "scope": .string("test")]))
        model = LibraryModel(runtime: runtime) { _ in throw CancellationError() }
        try await contain(photos, favorites: favorites, facts: facts)
    }

    func contain(
        _ photos: [Int], favorites: Set<Int> = [], facts: [Int: AssetMetadata] = [:]
    ) async throws {
        let entries = facts.map { AssetMetadataEntry(key: Self.key($0), metadata: $1) }
        var unread = photos.map { Self.asset($0, isFavorite: favorites.contains($0)) }
        try await run(LibraryModel.refreshEvent(requestPermission: false)) { effect in
            try Self.reply(to: effect, unread: &unread, facts: entries)
        }
    }

    func collect(
        _ photos: [Int],
        access: ScanAccess = .full,
        collections: [StoredCollection] = [],
        titles: [String] = ["Album"]
    ) async throws {
        try await run(["type": .string("refreshAlbums")]) { effect in
            guard effect == "appleAlbums" else { throw CancellationError() }
            let albums = titles.enumerated().map { index, title in
                StoredAlbum(
                    key: index == 0 ? Self.album : .init(provider: .apple, scope: "test", albumID: "album-\(index)"),
                    members: photos.map(Self.key),
                    permissions: AlbumPermissions(add: true, delete: true, remove: true, rename: true),
                    title: title
                )
            }
            return try .from(AlbumSnapshot(
                access: access, albums: albums, collections: collections, provider: .apple, scope: "test"
            ))
        }
    }

    private func run(_ event: [String: JSONValue], reply: (String?) throws -> JSONValue) async throws {
        var requests = try await runtime.update(.object(event))
        while !requests.isEmpty {
            let request = requests.removeFirst()
            requests += try await runtime.resolve(request, value: reply(request.effect["Io"]?.type), error: nil)
        }
        let failure = try await runtime.view().error
        XCTAssertNil(failure)
        try await model.publish(runtime.snapshot())
    }

    private static func reply(
        to effect: String?, unread: inout [StoredAsset], facts: [AssetMetadataEntry]
    ) throws -> JSONValue {
        let batch = Array(unread.prefix(256))
        switch effect {
        case "appleScanOpen":
            unread.removeFirst(batch.count)
            guard case var .object(opened) = try JSONValue.from(LibrarySnapshot(
                provider: .apple, scope: "test", assets: batch, access: .full
            )) else { throw CancellationError() }
            if !unread.isEmpty || !facts.isEmpty {
                opened["scan"] = .string("test")
            }
            return .object(opened)
        case "appleScanNext":
            unread.removeFirst(batch.count)
            return try .object([
                "assets": .from(batch), "metadata": .from(unread.isEmpty ? facts : []), "done": .bool(unread.isEmpty),
            ])
        case "appleScanClose": return .null
        default: throw CancellationError()
        }
    }

    func tile(_ photo: Int) async throws -> PhotoTile {
        let reply = try await query.viewerAnchor(.init(
            grouping: .all, key: Self.key(photo), spec: BrowserOptions(filter: .all, query: "", sort: .newest)
        ))
        let id = try XCTUnwrap(reply.cursor?.id)
        let found = try await query.tiles(.init(ids: [id])).tiles.first
        return try XCTUnwrap(found)
    }

    var query: LibraryQuery {
        get throws { try XCTUnwrap(model.query) }
    }

    /// Shows a photo the way one is that can only be looked at.
    func makeReadOnly(_ photo: Int) throws {
        var view = try XCTUnwrap(model.view)
        view.ordinarySelectedPresentation = [
            .init(currentVisibility: .timeline, generation: 1, key: Self.key(photo), proofID: "test"),
        ]
        model.ordinarySelected.receive(RuntimeSnapshot(revision: .max, view: view))
    }

    static let album = AlbumKey(provider: .apple, scope: "test", albumID: "album")

    static func key(_ photo: Int) -> AssetKey {
        AssetKey(provider: .apple, scope: "test", assetID: "photo-\(photo)")
    }

    private static func asset(_ photo: Int, isFavorite: Bool) -> StoredAsset {
        StoredAsset(
            appleVisibility: .visible,
            key: key(photo),
            name: "photo-\(photo).jpg",
            capturedAt: newest.addingTimeInterval(-Double(photo) * 86400),
            revision: "1",
            isFavorite: isFavorite
        )
    }
}

@MainActor func eventually(
    _ condition: () -> Bool, _ message: String = "", file: StaticString = #filePath, line: UInt = #line
) async throws {
    for _ in 0 ..< 500 where !condition() {
        try await Task.sleep(for: .milliseconds(10))
    }
    XCTAssertTrue(condition(), message, file: file, line: line)
}
