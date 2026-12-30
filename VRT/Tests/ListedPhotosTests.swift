import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class ListedPhotosTests: XCTestCase {
    private let spec = BrowserOptions(filter: .all, query: "", sort: .newest)

    func testPhotosLeaveTheScreenWithTheLibrary() async throws {
        let library = try await DatedLibrary([0, 1])
        let photos = ListedPhotos()
        await photos.follow(library.model, spec: spec)
        let window = try XCTUnwrap(photos.window)
        XCTAssertEqual(window.layout?.total, 2)
        await photos.follow(library.model, spec: spec)
        XCTAssertTrue(photos.window === window, "The place in the photos is kept")

        library.model.resetWindows()
        await photos.follow(library.model, spec: spec)
        XCTAssertNil(photos.window)
        XCTAssertNil(window.layout)

        try await library.contain([0, 1, 2])
        await photos.follow(library.model, spec: spec)
        XCTAssertEqual(photos.window?.layout?.total, 3)
    }

    func testAlbumsLeaveTheScreenWithTheLibrary() async throws {
        let library = try await DatedLibrary([0])
        try await library.collect([0])
        let pages = RowPages<AlbumSummary>(size: 20)
        await library.model.reload(pages, albumPage)
        XCTAssertEqual(pages.rows.count, 1)

        library.model.resetWindows()
        await library.model.reload(pages, albumPage)
        XCTAssertTrue(pages.rows.isEmpty)
        XCTAssertNil(library.model.errorMessage)
    }
}
