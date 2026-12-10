@testable import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class ImmichLockedCommandOrderingTests: XCTestCase {
    @MainActor func testReplacementWaitsForCloseCleanup() async throws {
        let fixture = try ImmichLockedPhotoFixture()
        let session = try await fixture.start().immichLocked
        defer { fixture.releaseHeld()
            session.close()
        }
        try await fixture.open()
        let sceneID = ImmichLockedFixtureData.sceneID
        let firstGrant = try XCTUnwrap(session.view(for: sceneID)?.grantID)

        fixture.holdCleanup = true
        let beforeClose = fixture.server.routes.count
        session.close()
        XCTAssertTrue(session.shielded)
        XCTAssertNil(session.view(for: sceneID))
        try await fixture.settle { fixture.heldCleanup != nil }

        open(session)
        XCTAssertTrue(session.connecting)
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertNil(session.view(for: sceneID), "The replacement cannot open while close is still draining")
        XCTAssertEqual(fixture.server.logins, 1)
        XCTAssertFalse(fixture.server.routes.dropFirst(beforeClose).contains("POST auth/logout"))
        fixture.holdCleanup = false
        fixture.releaseHeld()
        try await fixture.settle { session.view(for: sceneID) != nil && !session.connecting }
        XCTAssertNotEqual(session.view(for: sceneID)?.grantID, firstGrant)
        XCTAssertEqual(fixture.server.revokedTokens.count, 1)
        let cleanup = fixture.server.routes.dropFirst(beforeClose).filter {
            $0 == "POST auth/session/lock" || $0 == "POST auth/logout"
        }
        XCTAssertEqual(cleanup, ["POST auth/session/lock", "POST auth/logout"])
    }

    @MainActor func testRetiredRefreshFailureDoesNotApplyAfterClose() async throws {
        let fixture = try ImmichLockedPhotoFixture()
        let session = try await fixture.start().immichLocked
        defer { fixture.releaseHeld() }
        try await fixture.open()
        let sceneID = ImmichLockedFixtureData.sceneID
        var refreshDrained = false
        session.refreshCompleted = { _ in refreshDrained = true }
        fixture.holdStatus = true
        session.refresh(sceneID: sceneID)
        try await fixture.settle { fixture.heldStatus != nil }

        try await fixture.runtime.retireBridgeForTesting()
        do {
            _ = try await fixture.runtime.snapshot()
            XCTFail("Expected the runtime to retire")
        } catch is BridgeRuntimeRetired {}
        session.discardRuntimePresentation()
        fixture.releaseHeld()
        try await fixture.settle { refreshDrained }
        XCTAssertTrue(session.shielded)
        XCTAssertNil(session.view(for: sceneID))
        XCTAssertNil(session.error, "An old drain must not report its failure to the revoked session")
    }

    @MainActor func testScheduledRenewalAcknowledgesWhileOriginalReadIsHeld() async throws {
        let fixture = try ImmichLockedPhotoFixture()
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        try fixture.shell.immichLockedVideoAccess.installFilesForTesting(PrivateVideoFiles(
            testingRoot: root, availableBytes: { _ in 1_000_000_000 }
        ))
        let sceneID = ImmichLockedFixtureData.sceneID
        var video = try ImmichLockedFixtureData.asset(ImmichLockedFixtureData.firstID, name: "PRIVATE.MP4")
            .decode([String: JSONValue].self)
        video["type"] = .string("VIDEO")
        fixture.server.records = [.object(video)]
        let session = try await fixture.start().immichLocked
        var read: CheckedContinuation<Void, Never>?
        let readStarted = expectation(description: "Rust issued the original video read")
        session.executeEffect = { [weak fixture] _, operation, context in
            if operation.kind == .readImmichLockedVideo {
                readStarted.fulfill()
                await withCheckedContinuation { read = $0 }
                throw CancellationError()
            }
            guard let fixture else { throw CancellationError() }
            return try await fixture.execute(operation, context: context)
        }
        defer {
            read?.resume()
            session.close()
            fixture.releaseHeld()
        }
        try await fixture.open()
        let entry = try XCTUnwrap(session.view(for: sceneID)?.entries?.first(where: \.canPlayVideo))
        session.requestVideo(entryID: entry.id, sceneID: sceneID)
        guard await XCTWaiter.fulfillment(of: [readStarted], timeout: 3) == .completed else {
            XCTFail("The original read was not issued: \(session.error ?? "no session error")")
            return
        }
        try await fixture.settle { fixture.timerBarrier.timers.contains { !$0.expiry } }
        let initial = try XCTUnwrap(session.view(for: sceneID)?.videoAcquisition?.acknowledgedLeaseID)
        let check = try XCTUnwrap(fixture.timerBarrier.timers.lastIndex { !$0.expiry })
        try await Task.sleep(for: .milliseconds(100))
        fixture.timerBarrier.release(check)

        do {
            try await fixture.settle {
                session.view(for: sceneID)?.videoAcquisition?.acknowledgedLeaseID == initial + 1
            }
        } catch {
            XCTFail("Rust did not acknowledge the successor while the original read was held")
        }
        XCTAssertNil(session.view(for: sceneID)?.video)
    }

    @MainActor private func open(_ session: ImmichLockedLibrarySession) {
        session.open(
            sceneID: ImmichLockedFixtureData.sceneID,
            email: ImmichLockedFixtureData.email,
            password: ImmichLockedFixtureData.password,
            pinCode: ImmichLockedFixtureData.pin
        )
    }
}
