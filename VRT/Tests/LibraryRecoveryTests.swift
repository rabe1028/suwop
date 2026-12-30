@testable import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class LibraryRecoveryTests: XCTestCase {
    func testRestartedCoreKeepsTheChosenFilter() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await eventually { model.settled && model.gallery?.layout?.total == 1 }
        model.show(LibraryBrowse(conditions: [.favorite], sort: .oldest))
        try await eventually { model.gallery?.layout?.total == 0 }

        try await fixture.runtime.retireBridgeForTesting()
        do {
            _ = try await fixture.runtime.snapshot()
            XCTFail("The core must have stopped")
        } catch let error as BridgeRuntimeRetired {
            await model.recoverRuntime(after: 1, error: error)
        }
        try await eventually { model.runtimeRecovery == .idle && model.settled }
        XCTAssertEqual(model.libraryBrowse.conditions, [.favorite])
        try await eventually { model.view?.browser.conditions?.favorite == true && model.view?.browser.sort == .oldest }
        try await eventually { model.gallery?.spec.conditions?.favorite == true && model.gallery?.layout?.total == 0 }
    }

    func testStorageFilterWaitsWhileTheStorageIsOutOfReach() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await eventually { model.settled && model.gallery?.layout?.total == 1 }
        let apple = GalleryDestinationKey(provider: .apple, scope: "foreground-generated")
        XCTAssertEqual(model.libraryInfo?.destinations.map(\.key), [apple])
        model.show(LibraryBrowse(conditions: [.favorite], destination: apple))
        try await eventually { model.gallery?.spec.destination == apple }

        fixture.holdScan = true
        model.reconcileAppleAuthorization(.denied)
        try await eventually { fixture.heldScan != nil }
        fixture.heldScan?.resume(throwing: SuwopError("Denied"))
        fixture.heldScan = nil
        try await eventually { model.settled && model.libraryInfo?.destinations.isEmpty == true }
        XCTAssertEqual(model.libraryBrowse.destination, apple)
        XCTAssertEqual(model.galleryStorageChoices.map(\.id), [apple])

        model.reconcileAppleAuthorization(.limited)
        try await eventually { fixture.heldScan != nil }
        fixture.heldScan?.resume(returning: fixture.snapshot(.limited))
        fixture.heldScan = nil
        try await eventually { model.settled && model.libraryInfo?.destinations.map(\.key) == [apple] }
        XCTAssertEqual(model.libraryBrowse.destination, apple)
        XCTAssertEqual(model.gallery?.spec.destination, apple)
    }

    func testStorageThatIsGoneLeavesTheFilter() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await eventually { model.settled && model.gallery?.layout?.total == 1 }
        model.show(LibraryBrowse(conditions: [.kind(.videos)], destination: .init(provider: .immich, scope: "gone")))
        try await eventually { model.settled && model.libraryBrowse == LibraryBrowse(conditions: [.kind(.videos)]) }
        try await eventually {
            model.gallery?.spec.destination == nil && model.gallery?.spec.conditions?.kinds == [.videos]
        }
    }

    func testAlbumsThatCannotBeReadDoNotInterruptASearch() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await eventually { model.settled }
        fixture.albumFailure = "Out of reach"
        model.loadAlbums()
        try await eventually { model.settled && model.view?.error == "Out of reach" }
        XCTAssertNil(model.errorMessage)
        XCTAssertEqual(fixture.albumReads, 1)

        fixture.holdScan = true
        model.refresh()
        try await eventually { fixture.heldScan != nil }
        model.loadAlbums()
        fixture.holdScan = false
        fixture.heldScan?.resume(returning: fixture.snapshot(.full))
        fixture.heldScan = nil
        try await eventually { model.settled && fixture.albumReads == 2 }
        XCTAssertNil(model.errorMessage)

        model.refreshAlbums()
        try await eventually { model.settled && fixture.albumReads == 3 }
        XCTAssertEqual(model.errorMessage, "Out of reach")

        fixture.albumFailure = nil
        model.loadAlbums()
        try await eventually { model.settled && fixture.albumReads == 4 }
        model.loadAlbums()
        try await eventually { model.settled }
        XCTAssertEqual(fixture.albumReads, 4, "Albums that were read follow the library by themselves")
    }

    func testTimeZoneChangeDuringOtherWorkIsFollowedAfterwards() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await eventually { model.settled }
        fixture.holdScan = true
        model.refresh()
        try await eventually { fixture.heldScan != nil }
        let scans = fixture.scans
        model.refreshAfterTimeZoneChange()
        XCTAssertEqual(fixture.scans, scans)
        fixture.holdScan = false
        fixture.heldScan?.resume(returning: fixture.snapshot(.full))
        fixture.heldScan = nil
        try await eventually { model.settled }
        XCTAssertEqual(fixture.scans, scans + 1)
    }
}
