import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class ViewerPhotosTests: XCTestCase {
    func testViewerTurnsThroughTheOrderItWasOpenedIn() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = try await open(1, in: library)
        XCTAssertEqual(photos.index, 1)
        XCTAssertEqual(photos.total, 3)
        try await eventually { photos.neighbours.next != nil }
        photos.show(2)
        XCTAssertEqual(shown(photos), 2)
        XCTAssertNil(photos.neighbours.next)
        photos.show(3)
        XCTAssertEqual(shown(photos), 2, "There is nothing after the last photo")
    }

    func testDistantPhotoAppearsOnceItIsRead() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let photos = try await open(0, in: library)
        photos.show(599)
        XCTAssertEqual(photos.index, 599)
        XCTAssertEqual(shown(photos), 0)
        try await expect(599, in: photos)
        photos.show(600)
        photos.show(-1)
        XCTAssertEqual(photos.index, 599)
    }

    func testDistantPhotoIsNotGivenUpWhileItIsRead() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let photos = try await open(0, in: library)
        photos.show(599)
        await photos.locate(in: library.model)
        XCTAssertEqual(photos.index, 599)
        try await expect(599, in: photos)
    }

    func testRemovedPhotoGivesWayToTheNextOne() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = try await open(1, in: library)
        try await library.contain([0, 2])
        try await settle(photos, in: library)
        try await expect(2, in: photos)
        XCTAssertEqual(photos.index, 1)
        XCTAssertEqual(photos.total, 2)
    }

    func testRemovedLastPhotoGivesWayToTheOneBefore() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = try await open(2, in: library)
        try await library.contain([0, 1])
        try await settle(photos, in: library)
        try await expect(1, in: photos)
        XCTAssertEqual(photos.index, 1)
    }

    func testPhotoKeepsItsPlaceWhenAnEarlierOneArrives() async throws {
        let library = try await DatedLibrary([1, 2])
        let photos = try await open(1, in: library)
        XCTAssertEqual(photos.index, 0)
        try await add(0, before: photos, in: library)
        photos.arrive()
        XCTAssertEqual(shown(photos), 1, "The place in the new order is not known yet")
        XCTAssertNil(photos.neighbours.next)
        photos.turn(by: 1)
        XCTAssertEqual(shown(photos), 1)
        try await settle(photos, in: library)
        try await eventually { photos.index == 1 }
        XCTAssertEqual(shown(photos), 1)
        photos.turn(by: 1)
        XCTAssertEqual(shown(photos), 2)
    }

    func testSwipeThatOutlastsAnOrderEndsOnItsOwnPhoto() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        let photos = try await open(1, in: library)
        let next = try await library.tile(2)
        try await add(0, before: photos, in: library)
        try await settle(photos, in: library)
        photos.turned(to: next, at: 1)
        XCTAssertEqual(shown(photos), 2)
        try await settle(photos, in: library)
        try await eventually { photos.index == 2 }
        XCTAssertEqual(shown(photos), 2)
    }

    func testVisitedPhotoIsShownAtItsPlace() async throws {
        let library = try await DatedLibrary([0, 1, 2, 3])
        let photos = try await open(0, in: library)
        try await photos.visit(library.tile(3))
        XCTAssertEqual(shown(photos), 3)
        try await settle(photos, in: library)
        try await eventually { photos.index == 3 }
        XCTAssertEqual(shown(photos), 3)
    }

    func testVisitedPhotoJoinsAListThatLacksIt() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let listed = try await [library.tile(2), library.tile(0)]
        let photos = ViewerPhotos(ViewerRequest(listed[0], source: .listed(listed)))
        try await photos.visit(library.tile(1))
        XCTAssertEqual(shown(photos), 1)
        XCTAssertEqual(photos.total, 3)
        await photos.locate(in: library.model)
        XCTAssertEqual(shown(photos), 1)
        try await photos.visit(library.tile(2))
        XCTAssertEqual(photos.index, 0)
        XCTAssertEqual(photos.total, 3, "A photo is listed only once")
    }

    func testPhotoOutsideOfTheOrderIsShownWithoutNeighbours() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = try await open(1, among: .favorites, in: library)
        XCTAssertEqual(shown(photos), 1)
        XCTAssertNil(photos.index)
        XCTAssertFalse(photos.missing)
    }

    func testPhotoStaysWhenItIsNoLongerAFavorite() async throws {
        let library = try await DatedLibrary([0, 1, 2, 3], favorites: [0, 1, 2])
        let photos = try await open(1, among: .favorites, in: library)
        try await library.contain([0, 1, 2, 3], favorites: [0, 2])
        try await settle(photos, in: library)
        XCTAssertEqual(shown(photos), 1)
        XCTAssertEqual(photos.index, 1)
        XCTAssertEqual(photos.total, 3)
        photos.turn(by: 1)
        XCTAssertEqual(shown(photos), 2)
        photos.turn(by: -1)
        XCTAssertEqual(shown(photos), 1, "The way back leads to the same photo")
        photos.turn(by: -1)
        XCTAssertEqual(shown(photos), 0)
    }

    func testPhotoReturnsToItsPlaceAsAFavorite() async throws {
        let library = try await DatedLibrary([0, 1, 2], favorites: [0, 1, 2])
        let photos = try await open(1, among: .favorites, in: library)
        try await library.contain([0, 1, 2], favorites: [0, 2])
        try await settle(photos, in: library)
        try await library.contain([0, 1, 2], favorites: [0, 1, 2])
        try await settle(photos, in: library)
        XCTAssertEqual(shown(photos), 1)
        XCTAssertEqual(photos.index, 1)
        XCTAssertEqual(photos.total, 3)
    }

    func testLastFavoriteStaysOnScreen() async throws {
        let library = try await DatedLibrary([0, 1], favorites: [1])
        let photos = try await open(1, among: .favorites, in: library)
        try await library.contain([0, 1])
        try await settle(photos, in: library)
        XCTAssertEqual(shown(photos), 1)
        XCTAssertEqual(photos.total, 1)
        XCTAssertNil(photos.neighbours.next)
        XCTAssertNil(photos.neighbours.previous)
    }

    func testTwoPhotosLeaveTheFavoritesInTurn() async throws {
        let library = try await DatedLibrary([0, 1, 2, 3], favorites: [0, 1, 2, 3])
        let photos = try await open(1, among: .favorites, in: library)
        try await library.contain([0, 1, 2, 3], favorites: [0, 2, 3])
        try await settle(photos, in: library)
        photos.turn(by: 1)
        try await library.contain([0, 1, 2, 3], favorites: [0, 3])
        try await settle(photos, in: library)
        XCTAssertEqual(shown(photos), 2)
        XCTAssertEqual(photos.index, 1)
        XCTAssertEqual(photos.total, 3)
        try await eventually { photos.neighbours.next != nil }
        photos.turn(by: 1)
        XCTAssertEqual(shown(photos), 3)
    }

    func testEmptiedLibraryReportsTheMissingPhoto() async throws {
        let library = try await DatedLibrary([0])
        let photos = try await open(0, in: library)
        try await library.contain([])
        try await settle(photos, in: library)
        try await eventually { photos.missing }
        XCTAssertNil(photos.shown)
    }

    func testListedPhotosKeepTheirOwnOrder() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let found = try await [library.tile(2), library.tile(0), library.tile(1)]
        let photos = ViewerPhotos(ViewerRequest(found[1], source: .listed(found)))
        XCTAssertEqual(photos.index, 1)
        photos.show(0)
        XCTAssertEqual(shown(photos), 2)
        try await library.contain([0, 1])
        await photos.locate(in: library.model)
        XCTAssertEqual(shown(photos), 0)
        XCTAssertEqual(photos.total, 2)
    }

    func testReviewedCopyHasNoNeighbours() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = ViewerPhotos(ViewerRequest(key: DatedLibrary.key(1), source: .review))
        await photos.open(library.model)
        await photos.locate(in: library.model)
        XCTAssertEqual(shown(photos), 1)
        XCTAssertNil(photos.index)
        XCTAssertNil(photos.total)
    }

    private func open(
        _ photo: Int, among filter: PhotoFilter = .all, in library: DatedLibrary
    ) async throws -> ViewerPhotos {
        let order = BrowserOptions(filter: filter, query: "", sort: .newest)
        let photos = try await ViewerPhotos(ViewerRequest(library.tile(photo), source: .matching(order)))
        await photos.open(library.model)
        try await settle(photos, in: library)
        return photos
    }

    private func settle(_ photos: ViewerPhotos, in library: DatedLibrary) async throws {
        for _ in 0 ..< 500 {
            let place = photos.place
            await photos.locate(in: library.model)
            if place == photos.place, place.layout == library.model.catalogSeq {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTFail("The viewer did not follow the library")
    }

    private func add(_ photo: Int, before photos: ViewerPhotos, in library: DatedLibrary) async throws {
        let layout = photos.place.layout
        try await library.contain(Array(photo ... 2))
        try await eventually { photos.place.layout != layout }
    }

    private func expect(_ photo: Int, in photos: ViewerPhotos, line: UInt = #line) async throws {
        try await eventually({
            photos.arrive()
            return self.shown(photos) == photo
        }, line: line)
    }

    private func shown(_ photos: ViewerPhotos) -> Int? {
        photos.shown.flatMap { Int($0.preview.key.assetID.dropFirst("photo-".count)) }
    }
}
