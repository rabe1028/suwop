import Combine
import Foundation
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class LibraryPerformanceTests: XCTestCase {
    func testPreparedRowsFollowRustOrderAndRejectOlderPublication() async throws {
        let model = try SnapshotFixtures.model()
        let query = try XCTUnwrap(model.query)
        var view = try XCTUnwrap(model.view)
        view.browser.sort = .oldest
        var snapshot = RuntimeSnapshot(revision: 2, view: view)
        snapshot.query = query
        model.publish(snapshot)
        let window = try XCTUnwrap(model.gallery)
        window.show([1])
        let sections = try await query.sections(.init(grouping: .all, limit: 1, spec: view.browser))
        let cursor = try XCTUnwrap(sections.sections.first?.start)
        let expected = try await query.page(.init(
            anchor: cursor,
            grouping: .all,
            limit: 2,
            skip: 0,
            spec: view.browser
        ))
        for _ in 0 ..< 200 where window.tile(row: 1, column: 1) == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(expected.tiles.count, 2)
        XCTAssertEqual((0 ..< 2).compactMap { window.tile(row: 1, column: $0)?.id }, expected.tiles.map(\.id))
        view.browser.query = "missing-photo"
        snapshot = RuntimeSnapshot(revision: 1, view: view)
        snapshot.query = query
        model.publish(snapshot)
        XCTAssertTrue(model.gallery === window)
        XCTAssertEqual(window.visibleTile?.id, expected.tiles.first?.id)
        snapshot = RuntimeSnapshot(revision: 3, view: view)
        snapshot.query = query
        model.publish(snapshot)
        for _ in 0 ..< 200 where model.gallery?.layout == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        XCTAssertEqual(model.gallery?.layout?.total, 0)
        XCTAssertNil(model.gallery?.visibleTile)
    }

    func testProgressDoesNotInvalidateGalleryAndAuthorityIndexIsReplaced() async throws {
        let model = try SnapshotFixtures.model()
        let photo = try await model.loadFixturePhoto()
        var changes = 0
        let observation = model.objectWillChange.sink { changes += 1 }
        model.progress.value = "1 / 50000"
        model.progress.value = "2 / 50000"
        XCTAssertEqual(changes, 0)
        XCTAssertFalse(model.operationKeys(photo).isEmpty)
        var view = try XCTUnwrap(model.view)
        view.privateContentRevision += "-revoked"
        model.publish(RuntimeSnapshot(revision: 1, view: view))
        XCTAssertTrue(model.operationKeys(photo).isEmpty, "A removed permission must not survive in the index")
        withExtendedLifetime(observation) {}
    }

    func testAddingPhotosDoesNotInvalidateExistingThumbnails() async throws {
        let model = try await FixtureCatalog.sample(root: FixtureCatalog.directory())
        let runtime = try XCTUnwrap(model.runtime)
        let first = try await model.loadFixturePhoto()
        var added = try XCTUnwrap(first.assets.first)
        added.key.assetID = "new-photo"
        added.name = "new.jpg"
        let before = model.thumbnailGeneration
        try await FixtureCatalog.scan(runtime, snapshot: LibrarySnapshot(
            provider: .apple, scope: "test", assets: first.assets + [added], access: .full
        ))
        try await model.publish(runtime.snapshot())
        XCTAssertEqual(model.thumbnailGeneration, before)
        try await FixtureCatalog.scan(runtime, snapshot: LibrarySnapshot(
            provider: .apple, scope: "test", assets: first.assets, access: .full
        ))
        try await model.publish(runtime.snapshot())
        XCTAssertNotEqual(model.thumbnailGeneration, before)
    }

    func testLargeLibraryLookupBeforeAfterBenchmark() async throws {
        let model = try SnapshotFixtures.model()
        let photo = try await model.loadFixturePhoto()
        let keys = (0 ..< 50000).map {
            AssetKey(provider: .apple, scope: "benchmark", assetID: String($0))
        } + photo.assets.map(\.key)
        let clock = ContinuousClock()
        var before: [AssetKey] = []
        let beforeDuration = clock.measure {
            for _ in 0 ..< 200 {
                before = photo.assets.map(\.key).filter(keys.contains)
            }
        }
        var after: [AssetKey] = []
        let afterDuration = clock.measure {
            for _ in 0 ..< 200 {
                after = model.operationKeys(photo)
            }
        }
        XCTAssertEqual(before, after)
        print("PERFORMANCE lookup 50000 assets / 200 tiles: before=\(beforeDuration), after=\(afterDuration)")
    }
}
