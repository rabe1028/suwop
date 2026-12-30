import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class RecentPhotosTests: XCTestCase {
    @MainActor private func viewed(_ photo: Int, copies: [Int] = []) -> ViewedPhoto {
        ViewedPhoto(key: DatedLibrary.key(photo), copies: Set(copies.map(DatedLibrary.key)))
    }

    @MainActor func testTheLatestPhotosAreKeptOnceWhicheverCopyWasOpened() {
        var recent = RecentPhotos()
        recent.add(viewed(1, copies: [1, 2]))
        recent.add(viewed(3, copies: [3]))
        recent.add(viewed(2, copies: [1, 2]))
        XCTAssertEqual(recent.keys, [2, 3].map(DatedLibrary.key))
        XCTAssertEqual(RecentPhotos(rawValue: recent.rawValue), recent)
        let names = recent.rawValue.matches(of: /"(assetID|provider|scope)":/).map(\.output.1)
        XCTAssertEqual(names, ["assetID", "provider", "scope", "assetID", "provider", "scope"])
        for photo in 100 ..< 100 + RecentPhotos.most {
            recent.add(viewed(photo))
        }
        XCTAssertEqual(recent.keys.count, RecentPhotos.most)
        XCTAssertFalse(recent.keys.contains(DatedLibrary.key(2)))
        XCTAssertNil(RecentPhotos(rawValue: "{}"))
    }

    @MainActor func testPhotosThatAreNoLongerShownAreLeftOutUntilTheyReturn() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        var recent = RecentPhotos()
        for photo in [0, 2, 1] {
            recent.add(viewed(photo))
        }
        let query = try library.query
        let shown = try await recent.tiles(query)
        XCTAssertEqual(shown.map(\.preview.key), [1, 2, 0].map(DatedLibrary.key))
        try await library.contain([0, 1])
        let withdrawn = try await recent.tiles(query)
        XCTAssertEqual(withdrawn.map(\.preview.key), [1, 0].map(DatedLibrary.key))
        let nothing = try await RecentPhotos().tiles(query)
        XCTAssertTrue(nothing.isEmpty)
    }

    @MainActor func testOnlyADescribedPhotoOfTheOrdinaryLibraryIsRecorded() async throws {
        let library = try await DatedLibrary([0, 1])
        let model = library.model
        let tile = try await library.tile(0)
        let photos = ViewerPhotos(ViewerRequest(tile))
        XCTAssertNil(ViewedPhoto(photos, in: model, isRecording: true))
        await photos.describe(in: model)
        XCTAssertEqual(ViewedPhoto(photos, in: model, isRecording: true), viewed(0, copies: [0]))
        XCTAssertNil(ViewedPhoto(photos, in: model, isRecording: false))

        let reviewed = ViewerPhotos(ViewerRequest(tile, source: .review))
        await reviewed.describe(in: model)
        XCTAssertNotNil(reviewed.photo(in: model))
        XCTAssertNil(ViewedPhoto(reviewed, in: model, isRecording: true))

        try await library.contain([1])
        await photos.describe(in: model)
        XCTAssertNil(ViewedPhoto(photos, in: model, isRecording: true))
    }
}
