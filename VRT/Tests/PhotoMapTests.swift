import MapKit
import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class PhotoMapTests: XCTestCase {
    @MainActor func testTheFirstMapNarrowsToThePhotos() async throws {
        let model = try await located([(35.68, 139.76), (34.69, 135.50), (35.68, 139.76)])
        let query = try XCTUnwrap(model.query)
        var reads = 0
        let extent = try await PhotoMapExtent { region in
            reads += 1
            let request = try XCTUnwrap(PhotoMap(region, across: PhotoMapExtent.across))
            return try await query.photoMap(request).map {
                try .init(latitude: XCTUnwrap($0.latitude), longitude: XCTUnwrap($0.longitude))
            }
        }.find()
        let region = try XCTUnwrap(extent)
        XCTAssertLessThan(region.span.longitudeDelta, 12)
        XCTAssertLessThanOrEqual(reads, 10)
        for place in [(35.68, 139.76), (34.69, 135.50)] {
            XCTAssertLessThan(abs(place.0 - region.center.latitude), region.span.latitudeDelta / 2)
            XCTAssertLessThan(abs(place.1 - region.center.longitude), region.span.longitudeDelta / 2)
        }
        let request = try XCTUnwrap(PhotoMap(region, across: 6))
        let groups = try await query.photoMap(request)
        XCTAssertEqual(groups.map(\.count).sorted(), [1, 2])
        XCTAssertEqual(Set(groups.map(\.identifier)).count, 2)
        XCTAssertTrue(groups.allSatisfy { $0.cover != nil })
    }

    @MainActor func testOnePlaceStopsAtTheNarrowestMap() async throws {
        let extent = try await PhotoMapExtent { _ in [.init(latitude: 35, longitude: 139)] }.find()
        let region = try XCTUnwrap(extent)
        XCTAssertEqual(region.span.longitudeDelta, PhotoMapExtent.narrowest, accuracy: 0.001)
        XCTAssertEqual(region.center.latitude, 35, accuracy: 0.001)
    }

    @MainActor func testALibraryWithoutPlacesHasNoMap() async throws {
        let extent = try await PhotoMapExtent { _ in [] }.find()
        XCTAssertNil(extent)
    }

    @MainActor func testImpossibleRegionsAreNotRead() {
        var region = PhotoMapExtent.world
        XCTAssertNotNil(PhotoMap(region, across: 40))
        XCTAssertEqual(PhotoMap(region, across: 40)?.across, 20)
        XCTAssertNil(PhotoMap(region, across: 0))
        region.center.latitude = .nan
        XCTAssertNil(PhotoMap(region, across: 6))
    }

    @MainActor private func located(_ places: [(Double, Double)]) async throws -> LibraryModel {
        let model = try await FixtureCatalog.sample(root: FixtureCatalog.directory())
        let photo = try await model.loadFixturePhoto()
        let source = try XCTUnwrap(photo.assets.first)
        let assets = places.enumerated().map { index, place in
            var asset = source
            asset.key.assetID = "located-\(index)"
            asset.resources = []
            asset.latitude = place.0
            asset.longitude = place.1
            return asset
        }
        try await FixtureCatalog.scan(XCTUnwrap(model.runtime), snapshot: LibrarySnapshot(
            provider: .apple, scope: "test", assets: assets, access: .full
        ))
        return model
    }
}
