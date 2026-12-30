import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class PhotoGroupTests: XCTestCase {
    @MainActor func testTheViewerStaysInsideTheGroupItOpenedFrom() async throws {
        let library = try await DatedLibrary([0, 1, 2, 3, 4])
        let photos = try await viewer(of: [3, 1], in: library)
        try await eventually { photos.total == 2 && photos.index == 0 }
        XCTAssertEqual(photos.shown?.preview.key, DatedLibrary.key(1))
        XCTAssertNil(photos.neighbours.previous)
        photos.turn(by: 1)
        try await eventually { photos.shown?.preview.key == DatedLibrary.key(3) }
        XCTAssertNil(photos.neighbours.next)
        photos.turn(by: 1)
        XCTAssertEqual(photos.shown?.preview.key, DatedLibrary.key(3))
    }

    @MainActor func testAPhotoThatLeavesTheLibraryLeavesItsGroup() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = try await viewer(of: [0, 1], in: library)
        try await eventually { photos.total == 2 && photos.index == 0 }
        try await library.contain([1, 2])
        try await eventually { photos.total == 1 && photos.shown?.preview.key == DatedLibrary.key(1) }
        try await library.contain([2])
        try await eventually { photos.missing }
        let left = try await library.query.assetTiles(.init(keys: [DatedLibrary.key(0), DatedLibrary.key(1)]))
        XCTAssertTrue(left.isEmpty)
    }

    @MainActor private func viewer(of members: [Int], in library: DatedLibrary) async throws -> ViewerPhotos {
        let tiles = try await library.query.assetTiles(.init(keys: members.map(DatedLibrary.key)))
        XCTAssertEqual(tiles.map(\.key), members.map(DatedLibrary.key))
        let newest = try XCTUnwrap(members.min())
        let photos = try await ViewerPhotos(ViewerRequest(
            library.tile(newest),
            source: .matching(.records(.assets(.init(ids: tiles.map(\.asset)))))
        ))
        let following = Task { await photos.follow(library.model) }
        addTeardownBlock { following.cancel() }
        await photos.open(library.model)
        return photos
    }
}
