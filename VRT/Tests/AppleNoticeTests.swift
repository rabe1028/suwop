import Photos
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class AppleNoticeTests: XCTestCase {
    func testDismissedTransferErrorStaysDismissedAcrossPublications() throws {
        let model = try SnapshotFixtures.model()
        var view = try XCTUnwrap(model.view)
        view.error = "Interrupted"
        model.publish(RuntimeSnapshot(revision: 2, view: view))
        XCTAssertEqual(model.errorMessage, "Interrupted")
        model.errorMessage = nil
        model.publish(RuntimeSnapshot(revision: 3, view: view))
        XCTAssertNil(model.errorMessage)
        view.error = nil
        model.publish(RuntimeSnapshot(revision: 4, view: view))
        view.error = "Interrupted"
        model.publish(RuntimeSnapshot(revision: 5, view: view))
        XCTAssertEqual(model.errorMessage, "Interrupted")
    }

    private func settle(_ model: LibraryModel) async throws {
        for _ in 0 ..< 500 {
            if model.settled {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        throw SuwopError("Photo change did not settle")
    }

    func testWithoutHistoryRetiresImmediatelyBeforeRescan() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await settle(model)
        model.appleHistoryEnabled = false
        model.errorMessage = "Immich unavailable"
        let old = fixture.shell.beginWorkflow()
        let generation = model.thumbnailGeneration
        model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
        XCTAssertFalse(old.permits(sourceKeys: [fixture.asset.key]))
        XCTAssertNotEqual(generation, model.thumbnailGeneration)
        try await settle(model)
        XCTAssertEqual(fixture.scans, 2)
        XCTAssertEqual(model.libraryInfo?.appleAccess, .full)
        XCTAssertEqual(model.errorMessage, "Immich unavailable")
    }

    func testHeldScanDoesNotLeavePresentationsVisibleIndefinitely() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await settle(model)
        XCTAssertTrue(model.appleHistoryEnabled)
        XCTAssertTrue(model.canConfirmMove)
        fixture.holdScan = true
        model.refresh()
        XCTAssertFalse(model.canConfirmMove)
        for _ in 0 ..< 300 where fixture.heldScan == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        let scan = try XCTUnwrap(fixture.heldScan)
        let old = fixture.shell.beginWorkflow()
        let remote = AssetKey(provider: .immich, scope: "remote", assetID: "x")
        let key = fixture.asset.key
        model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
        let covered = fixture.shell.appleNotices.latest
        XCTAssertTrue(old.permits(sourceKeys: [key]))
        try await Task.sleep(for: .seconds(1))
        model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
        fixture.shell.appleNotices.complete(through: covered)
        try await Task.sleep(for: .milliseconds(1350))
        XCTAssertFalse(old.permits(sourceKeys: [key]))
        XCTAssertTrue(old.permits(sourceKeys: [remote]))
        fixture.heldScan = nil
        fixture.holdScan = false
        scan.resume(returning: fixture.snapshot(.full))
        try await settle(model)
        XCTAssertTrue(model.canConfirmMove)
        XCTAssertEqual(model.libraryInfo?.appleAccess, .full)
    }

    func testCoveredNoticeCancelsTimeout() async throws {
        let deadline = AppleNoticeDeadline()
        deadline.received(after: .milliseconds(10)) { XCTFail("An answered check expired") }
        deadline.complete(through: deadline.latest)
        try await Task.sleep(for: .milliseconds(50))
    }

    func testCompactingNoticesDoesNotReloadUnrelatedThumbnails() {
        let epoch = ContentPresentationEpoch()
        let visible = AssetKey(provider: .apple, scope: "local", assetID: "visible")
        let old = epoch.beginWorkflow()
        let stamp = epoch.revision(for: visible)
        epoch.invalidateApple(Set((0 ..< 10000).map {
            AssetKey(provider: .apple, scope: "local", assetID: String($0))
        }))
        epoch.invalidateApple([AssetKey(provider: .apple, scope: "local", assetID: "new")])
        XCTAssertEqual(epoch.revision(for: visible), stamp)
        XCTAssertFalse(old.permits(sourceKeys: [visible]))
        epoch.invalidateApple([visible])
        XCTAssertNotEqual(epoch.revision(for: visible), stamp)
    }
}
