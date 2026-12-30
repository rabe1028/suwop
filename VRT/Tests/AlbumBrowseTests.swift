import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class AlbumBrowseTests: XCTestCase {
    func testAnAlbumKeepsItsOwnOrderUntilAnotherIsChosen() async throws {
        let library = try await album([2, 0, 1])
        let original = try await photos(in: library, AlbumBrowse())
        XCTAssertEqual(original, [2, 0, 1])
        let newest = try await photos(in: library, AlbumBrowse(order: .newest))
        XCTAssertEqual(newest, [0, 1, 2])
        let oldest = try await photos(in: library, AlbumBrowse(order: .oldest))
        XCTAssertEqual(oldest, [2, 1, 0])
    }

    func testConditionsAndWordsFindOnlyPhotosOfTheAlbum() async throws {
        let library = try await album([2, 0, 1], favorites: [1, 3])
        let favorites = try await photos(in: library, AlbumBrowse(conditions: [.favorite]))
        XCTAssertEqual(favorites, [1])
        let named = try await photos(in: library, AlbumBrowse(query: "photo-2"))
        XCTAssertEqual(named, [2])
        let elsewhere = try await photos(in: library, AlbumBrowse(query: "photo-3"))
        XCTAssertEqual(elsewhere, [])
    }

    func testAnotherOrderShowsTheSamePhotos() {
        let browse = AlbumBrowse(conditions: [.favorite], query: "海", order: .oldest)
        XCTAssertEqual(browse.unordered, AlbumBrowse(conditions: [.favorite], query: "海"))
        XCTAssertTrue(browse.isNarrowed)
        XCTAssertFalse(AlbumBrowse(order: .oldest).isNarrowed)
    }

    func testAlbumsAreListedByNamePageByPage() async throws {
        let library = try await DatedLibrary([0])
        try await library.collect([0], titles: ["b", "a", "C", "d"])
        var titles: [String] = []
        var last: AlbumSummary?
        repeat {
            let page = try await library.query.albums(.init(after: last?.cursor, limit: 1, sort: .name))
            titles += page.map(\.title)
            last = page.last
        } while last != nil && titles.count < 10
        XCTAssertEqual(titles, ["a", "b", "C", "d"])
    }

    private func album(_ members: [Int], favorites: Set<Int> = []) async throws -> DatedLibrary {
        let library = try await DatedLibrary([0, 1, 2, 3], favorites: favorites)
        try await library.collect(members)
        return library
    }

    private func photos(in library: DatedLibrary, _ browse: AlbumBrowse) async throws -> [Int] {
        let spec = browse.options(in: DatedLibrary.album)
        let window = try library.model.makeWindow(.init(grouping: .all, spec: spec), reader: library.query)
        window.resize(1)
        await window.open()
        XCTAssertNil(window.failure)
        let count = try XCTUnwrap(window.layout?.total)
        window.show(Array(1 ..< Int(count) + 1))
        try await eventually { (1 ..< Int(count) + 1).allSatisfy { window.tile(row: $0, column: 0) != nil } }
        return try (1 ..< Int(count) + 1).map { row in
            let name = try XCTUnwrap(window.tile(row: row, column: 0)?.preview.key.assetID)
            return try XCTUnwrap(Int(name.dropFirst("photo-".count)))
        }
    }
}
