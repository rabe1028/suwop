import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoDetailsTests: XCTestCase {
    func testEveryWindowDescribesItsOwnPhoto() async throws {
        let library = try await DatedLibrary([0, 1])
        let model = library.model
        let (first, second) = try await (viewer(of: 0, in: library), viewer(of: 1, in: library))
        for (photos, number) in [(first, 0), (second, 1)] {
            let photo = try XCTUnwrap(photos.photo(in: model))
            XCTAssertEqual(photo.assets.map(\.key), [DatedLibrary.key(number)])
            XCTAssertNotNil(model.info(photo))
        }
        model.details[first] = nil
        XCTAssertNil(first.photo(in: model))
        XCTAssertNotNil(second.photo(in: model))
        model.details.withdraw()
        XCTAssertNil(second.photo(in: model))
    }

    func testTheLatestDescriptionOfASharedPhotoCounts() async throws {
        let library = try await DatedLibrary([0])
        let (first, second) = try await (viewer(of: 0, in: library), viewer(of: 0, in: library))
        let earlier = try XCTUnwrap(library.model.details[first])
        try await library.contain([0], favorites: [0])
        await first.describe(in: library.model)
        let later = try XCTUnwrap(library.model.details[first])
        XCTAssertNotEqual(earlier.members.first?.isFavorite, later.members.first?.isFavorite)

        var details = PhotoDetails()
        for (viewer, detail) in [(first, earlier), (second, earlier), (first, later), (second, later)] {
            details[viewer] = detail
            let shown = details.first { $0.id == detail.id }
            XCTAssertEqual(shown?.members.first?.isFavorite, detail.members.first?.isFavorite)
        }
    }

    func testWithdrawnApplePhotosAreDescribedAgainAfterTheCheck() async throws {
        let library = try await DatedLibrary([0])
        let model = library.model
        let photos = try await viewer(of: 0, in: library)
        let described = photos.subject(in: model)
        model.retireAppleDetail()
        XCTAssertNil(photos.photo(in: model))
        XCTAssertEqual(photos.subject(in: model), described)
        model.describeAgain()
        XCTAssertNotEqual(photos.subject(in: model), described)
        await photos.describe(in: model)
        XCTAssertNotNil(photos.photo(in: model))

        let settled = photos.subject(in: model)
        model.describeAgain()
        XCTAssertEqual(photos.subject(in: model), settled)
    }

    private func viewer(of photo: Int, in library: DatedLibrary) async throws -> ViewerPhotos {
        let photos = try await ViewerPhotos(ViewerRequest(library.tile(photo)))
        await photos.describe(in: library.model)
        return photos
    }
}
