import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class BurstTests: XCTestCase {
    func testBurstIsListedFromAnyOfItsPhotos() async throws {
        let library = try await library()
        let representative = try await library.tile(2).id
        for photo in [1, 2, 3] {
            let burst = try await burst(of: photo, in: library)
            XCTAssertEqual(burst?.photos.map(\.preview.key), [3, 2, 1].map(DatedLibrary.key))
            XCTAssertEqual(burst?.representative, representative)
        }
    }

    func testOtherPhotosHaveNoBurst() async throws {
        let library = try await library()
        let single = try await burst(of: 0, in: library)
        XCTAssertNil(single)
        let alone = try await burst(of: 4, in: library)
        XCTAssertNil(alone, "Nothing else is left of its burst")
    }

    func testReadOnlyPhotoIsNeitherListedNorCounted() async throws {
        let library = try await library()
        try library.makeReadOnly(2)
        let rest = try await burst(of: 1, in: library)
        XCTAssertEqual(rest?.photos.map(\.preview.key), [3, 1].map(DatedLibrary.key))
        XCTAssertNil(rest?.representative)
        let itself = try await burst(of: 2, in: library)
        XCTAssertNil(itself)
    }

    func testBurstEndsOnceItsOtherPhotosAreGone() async throws {
        let library = try await library()
        let tile = try await library.tile(1)
        try await library.contain([0, 1, 4])
        let burst = try await library.model.burst(of: tile.id)
        XCTAssertNil(burst)
    }

    private func library() async throws -> DatedLibrary {
        let library = try await DatedLibrary([])
        try await library.contain([0, 1, 2, 3, 4], facts: [
            1: fact("a"), 2: fact("a", represents: true), 3: fact("a"), 4: fact("b"),
        ])
        return library
    }

    private func burst(of photo: Int, in library: DatedLibrary) async throws -> Burst? {
        try await library.model.burst(of: library.tile(photo).id)
    }

    private func fact(_ burst: String, represents: Bool = false) -> AssetMetadata {
        AssetMetadata(burstID: burst, representsBurst: represents)
    }
}
