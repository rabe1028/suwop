import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class LibraryBrowseTests: XCTestCase {
    func testClearingLeavesTheOrderAndHiddenScreenshots() {
        let browse = LibraryBrowse(
            conditions: [.edited, .rating(atLeast: 4)],
            destination: .init(provider: .apple, scope: "test"),
            originalMatch: .noMatch,
            hidesScreenshots: true,
            sort: .oldest,
            grouping: .months
        )
        XCTAssertTrue(browse.isFiltered)
        XCTAssertEqual(browse.unfiltered, LibraryBrowse(hidesScreenshots: true, sort: .oldest, grouping: .months))
        XCTAssertFalse(browse.unfiltered.isFiltered)
    }

    func testAnOrderShowsTheSamePhotosAndHiddenScreenshotsDoNot() {
        let browse = LibraryBrowse(conditions: [.favorite])
        XCTAssertEqual(browse.unordered, LibraryBrowse(conditions: [.favorite], sort: .oldest).unordered)
        XCTAssertNotEqual(
            browse.unordered, LibraryBrowse(conditions: [.favorite], hidesScreenshots: true).unordered
        )
    }

    func testChosenKindsWidenAndOtherConditionsNarrow() async throws {
        let library = try await DatedLibrary([0, 1, 2, 3], favorites: [1, 2], facts: [
            0: AssetMetadata(kinds: [.screenshots]),
            1: AssetMetadata(kinds: [.panoramas]),
            2: AssetMetadata(isEdited: true, kinds: [.screenshots]),
        ])
        for (browse, found) in [
            (LibraryBrowse(conditions: [.kind(.screenshots), .kind(.panoramas)]), [0, 1, 2]),
            (LibraryBrowse(conditions: [.kind(.screenshots), .favorite]), [2]),
            (LibraryBrowse(conditions: [.edited]), [2]),
            (LibraryBrowse(hidesScreenshots: true), [1, 3]),
        ] {
            let layout = GalleryLayout(grouping: .all, spec: browse.options)
            let window = try library.model.makeWindow(layout, reader: library.query)
            await window.open()
            let total = try Int(XCTUnwrap(window.layout?.total))
            XCTAssertEqual((0 ..< total).map { window.tile(at: $0)?.preview.key }, found.map(DatedLibrary.key))
        }
    }
}
