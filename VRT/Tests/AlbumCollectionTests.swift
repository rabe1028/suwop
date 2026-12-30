import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class AlbumCollectionTests: XCTestCase {
    func testAnAlbumInsideFoldersIsFoundWithWhatItAllows() async throws {
        let library = try await DatedLibrary([1])
        try await library.collect([1], collections: [
            node("trips", kind: .folder, children: ["kyoto"]),
            node("kyoto", kind: .folder, parent: "trips", children: ["album"]),
            node("album", kind: .album, parent: "kyoto", abilities: [.move, .reorderPhotos]),
        ])
        let found = try await library.query.collection(DatedLibrary.album)
        XCTAssertEqual(found?.key, DatedLibrary.album)
        XCTAssertEqual(found?.abilities, [.move, .reorderPhotos])
    }

    func testAnAlbumAfterTheFirstPageIsFound() async throws {
        let library = try await DatedLibrary([1])
        let others = (0 ..< 230).map { node("other-\($0)", kind: .album) }
        try await library.collect([1], collections: others + [node("album", kind: .album, abilities: [.move])])
        let found = try await library.query.collection(DatedLibrary.album)
        XCTAssertEqual(found?.abilities, [.move])
    }

    func testAnUnknownAlbumOffersNothing() async throws {
        let library = try await DatedLibrary([1])
        try await library.collect([1], collections: [node("album", kind: .album, abilities: [.move])])
        let missing = try await library.query.collection(id("missing"))
        XCTAssertNil(missing)
    }

    private func id(_ name: String) -> AlbumKey {
        AlbumKey(provider: .apple, scope: "test", albumID: name)
    }

    private func node(
        _ name: String,
        kind: CollectionKind,
        parent: String? = nil,
        children: [String] = [],
        abilities: [CollectionAbility] = []
    ) -> StoredCollection {
        StoredCollection(
            abilities: abilities,
            children: children.map(id),
            key: id(name),
            kind: kind,
            parent: parent.map(id),
            title: name
        )
    }
}
