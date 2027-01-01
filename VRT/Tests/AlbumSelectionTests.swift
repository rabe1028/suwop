import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

@MainActor final class AlbumSelectionTests: XCTestCase {
    private var chosen = Set<AssetKey>()

    func testChoiceOutlivesPhotosThatArriveAroundIt() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        chosen = Set([1, 2].map(DatedLibrary.key))
        try await library.contain([0, 1, 2, 3])
        await library.model.forgetStale(from: selection, adding: true, album: DatedLibrary.album)
        XCTAssertEqual(chosen, Set([1, 2].map(DatedLibrary.key)))
    }

    func testRemovedPhotosLeaveTheChoice() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        chosen = Set([1, 2].map(DatedLibrary.key))
        try await library.contain([1, 3])
        await library.model.forgetStale(from: selection, adding: true, album: DatedLibrary.album)
        XCTAssertEqual(chosen, [DatedLibrary.key(1)])
    }

    func testALargeChoiceLosesOnlyTheRemovedPhotos() async throws {
        let library = try await DatedLibrary(Array(0 ..< 120))
        chosen = Set((0 ..< 120).map(DatedLibrary.key))
        try await library.contain(Array(1 ..< 119))
        await library.model.forgetStale(from: selection, adding: true, album: DatedLibrary.album)
        XCTAssertEqual(chosen, Set((1 ..< 119).map(DatedLibrary.key)))
    }

    func testOnlyPhotosTheAlbumCanTakeOrGiveStayChosen() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        try await library.collect([2, 3])
        chosen = Set([1, 2].map(DatedLibrary.key))
        await library.model.forgetStale(from: selection, adding: true, album: DatedLibrary.album)
        XCTAssertEqual(chosen, [DatedLibrary.key(1)])
        chosen = Set([1, 2].map(DatedLibrary.key))
        await library.model.forgetStale(from: selection, adding: false, album: DatedLibrary.album)
        XCTAssertEqual(chosen, [DatedLibrary.key(2)])
    }

    func testAPhotoChosenDuringTheCheckStaysChosen() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        try await library.collect([1, 2])
        chosen = [DatedLibrary.key(1)]
        let checking = Task {
            await library.model.forgetStale(from: selection, adding: false, album: DatedLibrary.album)
        }
        await Task.yield()
        chosen.insert(DatedLibrary.key(2))
        await checking.value
        XCTAssertEqual(chosen, Set([1, 2].map(DatedLibrary.key)))
    }

    func testAnotherScreenThatChoosesPhotosEndsTheEarlierChoice() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        let model = library.model
        let (first, second) = (model.selecting(on: UUID()), model.selecting(on: UUID()))
        first.wrappedValue = true
        try await model.select(library.tile(1), selected: true)
        try await eventually { model.selection.photos == 1 }

        second.wrappedValue = true
        try await model.select(library.tile(2), selected: true)
        XCTAssertFalse(first.wrappedValue)
        try await eventually { !model.gallerySelectionPending && model.selection.photos == 1 }
        let (earlier, later) = try await (library.tile(1), library.tile(2))
        XCTAssertFalse(earlier.selected)
        XCTAssertTrue(later.selected)

        first.wrappedValue = false
        XCTAssertTrue(second.wrappedValue)
        second.wrappedValue = false
        try await eventually { model.selection.photos == 0 }
    }

    func testTheChoiceWaitsForAnAlbumThatIsNotReadable() async throws {
        let library = try await DatedLibrary([1, 2, 3])
        try await library.collect([2, 3], access: .unavailable)
        chosen = Set([2, 3].map(DatedLibrary.key))
        await library.model.forgetStale(from: selection, adding: false, album: DatedLibrary.album)
        XCTAssertEqual(chosen, Set([2, 3].map(DatedLibrary.key)))
    }

    func testMoreThanFiveHundredPhotosAreSelectedAtOnce() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let window = try XCTUnwrap(library.model.gallery)
        try await eventually { window.layout?.total == 600 }
        let day = try XCTUnwrap(window.bands.first)
        let tiles = try await window.tiles(in: day)
        try library.model.select(XCTUnwrap(tiles), selected: true)
        try await eventually { library.model.selection.photos == 600 }
        XCTAssertNil(library.model.errorMessage)
    }

    func testAnotherFilterKeepsTheSelectedPhotosItShows() async throws {
        let library = try await DatedLibrary([0, 1, 2], favorites: [1])
        let model = library.model
        try await model.select([library.tile(1), library.tile(2)], selected: true)
        try await eventually { model.selection.photos == 2 }

        model.show(LibraryBrowse(conditions: [.favorite]))
        try await eventually { model.selection.photos == 1 }
        model.show(LibraryBrowse(sort: .oldest))
        try await eventually { !model.gallerySelectionPending && model.view?.browser.sort == .oldest }
        let kept = try await library.tile(1)
        let dropped = try await library.tile(2)
        XCTAssertTrue(kept.selected)
        XCTAssertFalse(dropped.selected)

        model.show(LibraryBrowse(conditions: [.kind(.videos)]))
        try await eventually { model.selection.photos == 0 }
        XCTAssertNil(model.errorMessage)
    }

    private func eventually(_ condition: () -> Bool) async throws {
        for _ in 0 ..< 500 where !condition() {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertTrue(condition())
    }

    private var selection: Binding<Set<AssetKey>> {
        Binding { self.chosen } set: { self.chosen = $0 }
    }
}
