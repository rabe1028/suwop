import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class AdditionDateTests: XCTestCase {
    func testTheOrderByDateAddedStillTellsWhenAPhotoWasTaken() async throws {
        let added = Date(timeIntervalSince1970: 1_800_000_000)
        let library = try await DatedLibrary([0, 1], facts: [
            0: AssetMetadata(addedAt: added),
            1: AssetMetadata(addedAt: added.addingTimeInterval(86400)),
        ])
        for (sort, first) in [(PhotoSort.newest, 0), (.addedNewest, 1)] {
            let spec = BrowserOptions(filter: .all, query: "", sort: sort)
            let window = try library.model.makeWindow(.init(grouping: .all, spec: spec), reader: library.query)
            await window.open()
            let tile = try XCTUnwrap(window.tile(at: 0))
            XCTAssertEqual(tile.preview.key, DatedLibrary.key(first))
            let photos = ViewerPhotos(ViewerRequest(tile, source: .matching(spec)))
            let captured = DatedLibrary.newest.addingTimeInterval(-Double(first) * 86400)
            XCTAssertEqual(photos.captureDate(in: library.model), sort.ordersByAddition ? nil : captured)
            await photos.describe(in: library.model)
            XCTAssertEqual(photos.captureDate(in: library.model), captured)
        }
    }
}
