import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class SlideshowTests: XCTestCase {
    private var fetched: [Int] = []
    private var unreadable: Set<Int> = []

    func testSlideshowEndsAfterTheLastPhoto() async throws {
        let library = try await library([0, 1, 2])
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await expect(0, in: show)
        show.move(by: 1)
        try await expect(1, in: show)
        show.move(by: 1)
        try await expect(2, in: show)
        show.move(by: 1)
        try await eventually { show.isOver }
        XCTAssertEqual(shown(show), 2)
        XCTAssertFalse(show.isPlaying)
        show.togglePlaying()
        try await expect(0, in: show)
        XCTAssertTrue(show.isPlaying)
    }

    func testRepeatedSlideshowStartsOver() async throws {
        let library = try await library([0, 1])
        let show = try await Slideshow(.matching(Self.everything), at: library.tile(1), model: library.model)
        show.repeats = true
        show.begin()
        try await expect(1, in: show)
        show.move(by: 1)
        try await expect(0, in: show)
        XCTAssertFalse(show.isOver)
        XCTAssertTrue(show.isPlaying)
    }

    func testSlideshowGoesBackFromWhereItStarted() async throws {
        let library = try await library([0, 1, 2])
        let show = try await Slideshow(.matching(Self.everything), at: library.tile(1), model: library.model)
        show.begin()
        try await expect(1, in: show)
        show.move(by: -1)
        try await expect(0, in: show)
        XCTAssertFalse(show.goesForward)
    }

    func testOnlyTheNextPhotoIsReadAhead() async throws {
        let library = try await library(Array(0 ..< 20))
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await eventually { self.fetched == [0, 1] }
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertEqual(fetched, [0, 1])
        show.move(by: 1)
        try await eventually { self.fetched == [0, 1, 2] }
    }

    func testUnreadablePhotoIsPassedOver() async throws {
        let library = try await library([0, 1, 2])
        unreadable = [1]
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await expect(0, in: show)
        show.move(by: 1)
        try await expect(2, in: show)
        XCTAssertNil(show.failure)
    }

    func testReadOnlyPhotoIsNeverRead() async throws {
        let library = try await library([0, 1, 2])
        try library.makeReadOnly(1)
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await expect(0, in: show)
        show.move(by: 1)
        try await expect(2, in: show)
        XCTAssertFalse(fetched.contains(1))
    }

    func testPhotoThatBecomesReadOnlyLeavesTheScreen() async throws {
        let library = try await library([0, 1])
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await expect(0, in: show)
        try library.makeReadOnly(0)
        XCTAssertNil(show.visible)
        await show.recheck()
        try await expect(1, in: show)
    }

    func testSlideshowStopsWhenNoPhotoCanBeRead() async throws {
        let library = try await library(Array(0 ..< 20))
        unreadable = Set(0 ..< 20)
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await eventually { show.failure != nil }
        XCTAssertFalse(show.isPlaying)
        XCTAssertEqual(Set(fetched), Set(0 ..< 5))
        unreadable = []
        show.retry()
        try await expect(0, in: show)
        XCTAssertNil(show.failure)
    }

    func testAFewPhotosThatCannotBeReadLeaveTheReasonOnScreen() async throws {
        let library = try await library([0, 1, 2])
        unreadable = [0, 1, 2]
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await eventually { show.failure != nil || show.isOver }
        XCTAssertEqual(show.failure, "Unreadable")
        XCTAssertFalse(show.isOver, "The screen would close without a word")
        XCTAssertFalse(show.isPlaying)
        unreadable = []
        show.retry()
        try await expect(0, in: show)
        XCTAssertNil(show.failure)
    }

    func testAnUnreadablePhotoAtTheEndEndsTheSlideshow() async throws {
        let library = try await library([0, 1])
        unreadable = [1]
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await expect(0, in: show)
        show.move(by: 1)
        try await eventually { show.failure != nil || show.isOver }
        XCTAssertTrue(show.isOver)
        XCTAssertNil(show.failure)
    }

    func testAReadOnlyPhotoAloneEndsTheSlideshow() async throws {
        let library = try await library([0])
        try library.makeReadOnly(0)
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await eventually { show.failure != nil || show.isOver }
        XCTAssertTrue(show.isOver)
        XCTAssertNil(show.slide)
        XCTAssertNil(show.failure)
        XCTAssertEqual(fetched, [])
    }

    func testRemovedPhotoGivesWay() async throws {
        let library = try await library([0, 1, 2])
        let show = try await Slideshow(.matching(Self.everything), at: library.tile(1), model: library.model)
        show.begin()
        try await expect(1, in: show)
        try await library.contain([0, 2])
        await show.recheck()
        XCTAssertNil(show.visible)
        try await expect(2, in: show)
    }

    func testPhotoLeavesTheScreenWhenTheAccessChanges() async throws {
        let library = try await library([0])
        let show = Slideshow(.matching(Self.everything), at: nil, model: library.model)
        show.begin()
        try await expect(0, in: show)
        library.model.invalidateThumbnails()
        XCTAssertNil(show.visible)
        await show.recheck()
        try await expect(0, in: show)
    }

    func testSelectedPhotosAreFoundThroughoutTheLibrary() async throws {
        let library = try await library(Array(0 ..< 600))
        let chosen = try await [library.tile(1), library.tile(300), library.tile(599)]
        library.model.select(chosen, selected: true)
        try await eventually { library.model.selection.photos == 3 }
        let opened = await library.model.slideshow(ofSelected: Self.everything)
        let request = try XCTUnwrap(opened)
        XCTAssertEqual(request.key, DatedLibrary.key(1))
        guard case let .chosen(ids) = request.slideshow else { return XCTFail("Every photo would be shown") }
        XCTAssertEqual(ids, chosen.map(\.id))
        let show = try Slideshow(XCTUnwrap(request.slideshow), at: request.tile, model: library.model)
        show.begin()
        for photo in [1, 300, 599] {
            try await expect(photo, in: show)
            show.move(by: 1)
        }
        try await eventually { show.isOver }
        show.move(by: -1)
        try await expect(300, in: show)
    }

    func testWithoutASelectionEveryPhotoIsShown() async throws {
        let library = try await library([0, 1])
        let request = await library.model.slideshow(ofSelected: Self.everything)
        guard case .matching = request?.slideshow else { return XCTFail("Expected the whole list") }
        XCTAssertEqual(request?.key, DatedLibrary.key(0))
    }

    func testAnEmptyListOpensNothing() async throws {
        let library = try await library([])
        let request = await library.model.slideshow(ofEvery: Self.everything)
        XCTAssertNil(request)
        XCTAssertNotNil(library.model.errorMessage)
    }

    func testAlbumSlideshowKeepsToItsPhotos() async throws {
        let library = try await library([0, 1, 2, 3])
        try await library.collect([1, 2, 3])
        let all = await library.model.slideshow(of: DatedLibrary.album, choosing: [])
        XCTAssertEqual(all?.key, DatedLibrary.key(1))
        let some = await library.model.slideshow(of: DatedLibrary.album, choosing: [DatedLibrary.key(3)])
        XCTAssertEqual(some?.key, DatedLibrary.key(3))
        let photos = try XCTUnwrap(all?.slideshow)
        let first = try XCTUnwrap(all?.tile)
        let second = try await photos.photo(1, from: first, library.query)
        XCTAssertEqual(second?.preview.key, DatedLibrary.key(2))
        let before = try await photos.photo(-1, from: first, library.query)
        XCTAssertNil(before)
    }

    func testAlbumSlideshowFollowsTheOrderAndTheConditionsOnScreen() async throws {
        let library = try await library([0, 1, 2, 3])
        try await library.collect([1, 2, 3])
        let oldest = AlbumBrowse(order: .oldest)
        let all = await library.model.slideshow(of: DatedLibrary.album, oldest, choosing: [])
        XCTAssertEqual(all?.key, DatedLibrary.key(3))
        let edited = AlbumBrowse(conditions: [.edited], order: .oldest)
        let none = await library.model.slideshow(of: DatedLibrary.album, edited, choosing: [])
        XCTAssertNil(none)
        let chosen: Set = [DatedLibrary.key(1), DatedLibrary.key(2)]
        let some = await library.model.slideshow(of: DatedLibrary.album, edited, choosing: chosen)
        guard case let .chosen(ids) = some?.slideshow else { return XCTFail("Every photo would be shown") }
        XCTAssertEqual(ids.count, 2)
        XCTAssertEqual(some?.key, DatedLibrary.key(2))
    }

    func testACopyUnderReviewHasNoSlideshow() {
        XCTAssertNil(SlideshowPhotos(.review, library: nil))
        XCTAssertNotNil(SlideshowPhotos(.library, library: nil))
    }

    func testReducedMotionRemovesEveryEffect() {
        for effect in SlideshowEffect.allCases {
            XCTAssertEqual(effect.reduced(true), .none)
            XCTAssertNil(effect.reduced(true).animation)
            XCTAssertEqual(effect.reduced(false), effect)
        }
    }

    func testScreenSleepsAgainAfterTheLastSlideshow() {
        var changes: [Bool] = []
        let screen = ScreenAwake { changes.append($0) }
        let (first, second) = (UUID(), UUID())
        screen.hold(first, false)
        XCTAssertEqual(changes, [])
        screen.hold(first, true)
        screen.hold(first, true)
        screen.hold(second, true)
        screen.hold(first, false)
        XCTAssertEqual(changes, [true])
        screen.hold(second, false)
        XCTAssertEqual(changes, [true, false])
    }

    private static let everything = BrowserOptions(filter: .all, query: "", sort: .newest)

    private func library(_ photos: [Int]) async throws -> DatedLibrary {
        let library = try await DatedLibrary(photos)
        library.model.fetchThumbnail = { [weak self] _, key, _, _ in
            let photo = try XCTUnwrap(Int(key.assetID.dropFirst("photo-".count)))
            self?.fetched.append(photo)
            guard self?.unreadable.contains(photo) == false else { throw SuwopError("Unreadable") }
            return PlatformImage()
        }
        return library
    }

    private func expect(_ photo: Int, in show: Slideshow, line: UInt = #line) async throws {
        try await eventually({ self.shown(show) == photo }, "Expected photo \(photo)", line: line)
    }

    private func shown(_ show: Slideshow) -> Int? {
        show.visible.flatMap { Int($0.tile.preview.key.assetID.dropFirst("photo-".count)) }
    }
}
