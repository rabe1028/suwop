import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoInfoTests: XCTestCase {
    func testOnlyCoordinatesOnTheGlobeAreShown() throws {
        for (latitude, longitude) in [
            (91, 0), (-90.1, 0), (0, 180.1), (0, -181), (.nan, 0), (0, .infinity), (nil, 0), (0, nil),
        ] as [(Double?, Double?)] {
            XCTAssertNil(PhotoPoint(latitude: latitude, longitude: longitude))
        }
        XCTAssertNotNil(PhotoPoint(latitude: 90, longitude: -180))
        let link = try XCTUnwrap(point(35.5, 139.25).appleMaps)
        XCTAssertEqual(link.host(), "maps.apple.com")
        XCTAssertTrue(link.query()?.contains("ll=35.5,139.25") == true)
    }

    func testANameIsReusedNearbyAndLookedUpFarAway() async throws {
        var asked: [PhotoPoint] = []
        let names = PhotoPlaceNames(limit: 1) {
            asked.append($0)
            return "place \(asked.count)"
        }
        let here = try point(35, 139)
        let far = try point(36, 139)
        var found = try await [names.name(near: here), names.name(near: point(35.0001, 139.0001))]
        XCTAssertEqual(found, ["place 1", "place 1"])
        found = await [names.name(near: far), names.name(near: far), names.name(near: here)]
        XCTAssertEqual(found, ["place 2", "place 2", "place 3"])
        XCTAssertEqual(asked, [here, far, here])
    }

    func testAFailedLookupStaysSilentAndIsTriedAgain() async throws {
        var attempts = 0
        let names = PhotoPlaceNames { _ in
            attempts += 1
            if attempts == 1 {
                throw SuwopError("Offline")
            }
            return "place"
        }
        let here = try point(35, 139)
        let place = PhotoPlace()
        await place.look(at: here, in: names)
        XCTAssertNil(place.name(of: here))
        await place.look(at: here, in: names)
        XCTAssertEqual(place.name(of: here), "place")
    }

    func testALateNameOfAnotherPhotoIsNotShown() async throws {
        let first = try point(35, 139)
        let second = try point(43, 141)
        var held: CheckedContinuation<Void, Never>?
        let names = PhotoPlaceNames {
            if $0 == first {
                await withCheckedContinuation { held = $0 }
                return "first"
            }
            return "second"
        }
        let place = PhotoPlace()
        let earlier = Task { await place.look(at: first, in: names) }
        try await eventually { held != nil }
        earlier.cancel()
        await place.look(at: second, in: names)
        held?.resume()
        await earlier.value
        XCTAssertEqual(place.name(of: second), "second")
        XCTAssertNil(place.name(of: first))
    }

    func testThePanelNamesTheAlbumsOfThePhoto() async throws {
        let library = try await DatedLibrary([0, 1])
        try await library.collect([0])
        let query = try library.query
        let list = PhotoAlbumList()
        for (photo, titles) in [(0, ["Album"]), (1, [])] {
            let detail = try await query.photoDetail(.init(id: library.tile(photo).id))
            try await list.read(detail.albums) { try await query.albums(.init(key: $0, limit: 1)).first }
            XCTAssertEqual(list.rows.map(\.title), titles)
            XCTAssertEqual(list.remaining, 0)
        }
    }

    func testOnlyTheAlbumsOnScreenAreRead() async throws {
        let keys = (0 ..< 30).map { AlbumKey(provider: .apple, scope: "test", albumID: "\($0)") }
        let list = PhotoAlbumList()
        var asked = 0
        let album: @MainActor (AlbumKey) -> AlbumSummary? = {
            asked += 1
            return Self.summary($0)
        }
        try await list.read(keys) { album($0) }
        XCTAssertEqual([asked, list.rows.count, list.remaining], [5, 5, 25])
        list.showMore()
        list.showMore()
        try await list.read(keys) { album($0) }
        XCTAssertEqual([list.rows.count, list.remaining], [30, 0])
    }

    private func point(_ latitude: Double, _ longitude: Double) throws -> PhotoPoint {
        try XCTUnwrap(PhotoPoint(latitude: latitude, longitude: longitude))
    }

    private static func summary(_ key: AlbumKey) -> AlbumSummary {
        AlbumSummary(
            cursor: AlbumCursor(ordinal: 0, scope: 0),
            fullAccess: true,
            key: key,
            permissions: AlbumPermissions(add: false, delete: false, remove: false, rename: false),
            title: key.albumID,
            visibleCount: 1
        )
    }
}
