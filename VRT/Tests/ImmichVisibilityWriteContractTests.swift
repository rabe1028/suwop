import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class ImmichVisibilityWriteContractTests: XCTestCase {
    @MainActor func testOrdinaryHintOffersVerificationWithoutAuthorizingMutationAndCloseRevokesIt() async throws {
        let fixture = try ImmichVisibilityPhotoFixture()
        let model = try await fixture.start()
        defer { model.immichLocked.close()
            fixture.releaseHeld()
        }
        let key = ImmichLockedFixtureData.key(ImmichVisibilityFixtureData.sourceID)
        let first = try await model.fixtureRecord(key)
        let initial = try XCTUnwrap(first.visibilityAction)
        XCTAssertEqual(initial.writeAvailability, .verificationRequired)
        XCTAssertFalse(initial.canLock)
        XCTAssertEqual(fixture.server.logins, 0)
        XCTAssertEqual(fixture.writes, 0)
        try await fixture.open()
        let second = try await model.fixtureRecord(key)
        let verified = try XCTUnwrap(second.visibilityAction)
        XCTAssertEqual(verified.writeAvailability, .supported)
        XCTAssertTrue(verified.canLock)
        XCTAssertEqual(fixture.server.mutationAttempts, 0)
        XCTAssertTrue(fixture.confirmations.isEmpty)
        model.immichLocked.close()
        try await fixture.settle { !model.immichLocked.visibility.busy && !model.immichLocked.busy }
        let current = try await model.fixtureRecord(key).visibilityAction
        XCTAssertEqual(current?.writeAvailability, .verificationRequired)
        XCTAssertFalse(current?.canLock ?? true)
    }

    @MainActor func testFreshDowngradeDisablesThePreviouslySupportedActionWithoutClosingReading() async throws {
        let fixture = try ImmichVisibilityPhotoFixture()
        let model = try await fixture.start()
        defer { model.immichLocked.close()
            fixture.releaseHeld()
        }
        try await fixture.open()
        let scene = ImmichLockedFixtureData.sceneID
        let grant = try XCTUnwrap(model.immichLocked.view(for: scene)?.grantID)
        let key = ImmichLockedFixtureData.key(ImmichVisibilityFixtureData.sourceID)
        let supported = try await model.fixtureRecord(key)
        XCTAssertEqual(supported.visibilityAction?.writeAvailability, .supported)
        fixture.server.serverVersion = .object([
            "major": .number(3), "minor": .number(2), "patch": .number(4), "prerelease": .null,
        ])
        // An idle snapshot from opening the library may arrive while the
        // prepare command is queued. Require a fresh probe after the change.
        let start = fixture.server.routes.count
        fixture.prepare(.locked)
        try await fixture.settle {
            fixture.server.routes.dropFirst(start).contains("GET server/version")
                && !model.immichLocked.visibility.busy && !model.immichLocked.busy
        }
        let current = try await model.fixtureRecord(key).visibilityAction
        XCTAssertEqual(current?.writeAvailability, .unsupported)
        XCTAssertFalse(current?.canLock ?? true)
        XCTAssertEqual(model.immichLocked.view(for: scene)?.grantID, grant)
        XCTAssertEqual(fixture.writes, 0)
        XCTAssertEqual(fixture.server.mutationAttempts, 0)
        XCTAssertTrue(fixture.confirmations.isEmpty)
    }

    @MainActor func testUnsupportedServerRetainsLockedPreviewAndUnknownInspectionWithoutAnotherMutation() async throws {
        let fixture = try ImmichVisibilityPhotoFixture()
        let model = try await fixture.start()
        defer { model.immichLocked.close()
            fixture.releaseHeld()
        }
        try await fixture.open()
        fixture.server.fault = .lostMutationReply
        fixture.prepare(.locked)
        try await fixture.settle {
            !model.immichLocked.visibility.busy && fixture.journal.immichVisibilityOperations.count == 1
        }
        let record = try XCTUnwrap(fixture.journal.immichVisibilityOperations.first)
        XCTAssertEqual(record.outcome, .unknown)
        model.immichLocked.close()
        try await fixture.settle { model.immichLocked.projection?.remoteLockConfirmed == true }
        fixture.server.serverVersion = .object([
            "major": .number(3), "minor": .number(2), "patch": .number(4), "prerelease": .null,
        ])
        try await fixture.open()
        model.immichLocked.visibility.inspect(recordID: record.id, sceneID: ImmichLockedFixtureData.sceneID)
        try await fixture.settle {
            !model.immichLocked.visibility.busy &&
                model.immichLocked.visibility.projection?.history?.first?.observation == .locked
        }
        XCTAssertEqual(model.immichLocked.visibility.projection?.history?.first?.outcome, .unknown)
        let scene = ImmichLockedFixtureData.sceneID
        model.immichLocked.refresh(sceneID: scene)
        try await fixture.settle {
            !model.immichLocked.busy && model.immichLocked.listing.page?.entries.isEmpty == false
        }
        let entry = try XCTUnwrap(model.immichLocked.listing.page?.entries.first)
        XCTAssertEqual(entry.visibilityAction.writeAvailability, .unsupported)
        XCTAssertFalse(entry.visibilityAction.canShowArchive || entry.visibilityAction.canShowTimeline)
        model.immichLocked.requestImage(entryID: entry.id, sceneID: scene)
        try await fixture.settle { model.immichLocked.view(for: scene)?.image != nil }
        XCTAssertGreaterThan(fixture.lockedReads, 0)
        XCTAssertEqual(fixture.server.mutationAttempts, 1)
        XCTAssertEqual(fixture.confirmations.count, 1)
    }
}
