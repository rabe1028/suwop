import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class ImmichArchiveTests: XCTestCase {
    @MainActor func testOpenRequestedWhileBusyDoesNotTakeOwnershipAfterConfirmation() async throws {
        let fixture = try ImmichArchivePhotoFixture()
        let session = try await fixture.start().immichArchive
        let owner = ImmichArchivePhotoFixture.sceneID
        let other = "BBBBBBBB-BBBB-4BBB-8BBB-BBBBBBBBBBBB"
        defer {
            fixture.releaseHeld()
            session.close(sceneID: owner)
            session.close(sceneID: other)
        }

        fixture.holdConfirmation = true
        fixture.accept = false
        fixture.prepare(.archive)
        try await fixture.settle { fixture.heldConfirmation != nil }
        XCTAssertTrue(session.busy)
        session.sceneChanged(sceneID: other, phase: .active)
        session.open(sceneID: other)
        fixture.releaseHeld()
        try await fixture.settle { !session.busy }

        XCTAssertEqual(session.projection?.sceneID, owner)
        XCTAssertNil(session.view(for: other))
        session.open(sceneID: other)
        try await fixture.settle { session.view(for: other) != nil && !session.busy }
        XCTAssertNil(session.view(for: owner))
        XCTAssertEqual(fixture.server.mutationAttempts, 0)
    }

    @MainActor func testVideoOrdinaryRoundtripRetainsOriginalFactsAndNeverAcquiresPINAuthority() async throws {
        let fixture = try ImmichArchivePhotoFixture(video: true)
        let model = try await fixture.start()
        defer {
            model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            fixture.releaseHeld()
        }
        let albums = fixture.server.albumMembers
        for destination in [ImmichArchiveDestination.archive, .timeline] {
            let reply = try await model.fixtureRecord(ImmichArchiveFixtureServer.key)
            let asset = try XCTUnwrap(reply.asset)
            XCTAssertEqual(asset.resources.map(\.role), [.video])
            XCTAssertTrue(asset.inventoryComplete)
            XCTAssertEqual(reply.archiveAction?.to, destination)
            XCTAssertFalse(reply.visibilityAction?.canLock ?? true)
            XCTAssertNil(reply.visibilityAction?.reason)
            XCTAssertEqual(reply.visibilityAction?.writeAvailability, .unsupported)
            fixture.prepare(destination)
            try await fixture
                .settle { !model.immichArchive.busy && !fixture.journal.immichVisibilityOperations.isEmpty }
            XCTAssertEqual(fixture.server.record["visibility"].string, destination.rawValue)
            XCTAssertEqual(fixture.server.record["type"].string, "VIDEO")
            XCTAssertTrue(fixture.server.originalsIntact)
            XCTAssertEqual(fixture.server.albumMembers, albums)
            model.refresh()
            try await fixture.settle { !model.isBusy }
        }
        XCTAssertEqual(fixture.server.mutationAttempts, 2)
        XCTAssertEqual(fixture.server.authenticationRequests, 0)
        XCTAssertEqual(fixture.deviceAuthCalls, 0)
        XCTAssertTrue(fixture.confirmations.allSatisfy {
            $0.selectedItemDisclosure.contains("関連する写真や動画の表示先は変わりません。")
        })
        XCTAssertTrue(fixture.confirmations.last?.selectedItemDisclosure.contains("ほかの Immich アプリ") == true)
    }

    @MainActor func testPINFreeBothDirectionsPreserveAlbumsOriginalFactsAndIndependentAppleCopy() async throws {
        let fixture = try ImmichArchivePhotoFixture(appleCopy: true)
        let model = try await fixture.start()
        defer { model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            fixture.releaseHeld()
        }
        let albums = fixture.server.albumMembers
        let checksum = fixture.server.record["checksum"].string
        let apple = try XCTUnwrap(fixture.appleAssets.first)
        for to in [ImmichArchiveDestination.archive, .timeline] {
            fixture.prepare(to)
            try await fixture.settle {
                !model.immichArchive.busy && fixture.journal.immichVisibilityOperations.last?.to.rawValue == to.rawValue
                    && fixture.journal.immichVisibilityOperations.last?.outcome == .applied
            }
            XCTAssertTrue(fixture.durableBeforePUT)
            XCTAssertEqual(fixture.server.record["visibility"].string, to.rawValue)
            XCTAssertEqual(fixture.server.record["checksum"].string, checksum)
            XCTAssertEqual(fixture.server.albumMembers, albums)
            XCTAssertEqual(fixture.journal.immichVisibilityOperations.last?.kind, .ordinaryArchive)
            let view = try await fixture.runtime.view()
            do {
                let permitted = try await model.ordinaryAccess(apple.key)
                XCTAssertTrue(permitted)
            }
            XCTAssertNil(view.immichVisibilityView.history)
            XCTAssertEqual(view.immichLockedView.state, .locked)
            model.refresh()
            try await fixture.settle { !model.isBusy && (model.gallery?.layout?.total ?? 0) > 0 }
        }
        XCTAssertEqual(fixture.server.mutationAttempts, 2)
        XCTAssertEqual(fixture.server.authenticationRequests, 0)
        XCTAssertEqual(fixture.deviceAuthCalls, 0)
        let copy = try await model.fixtureRecord(apple.key)
        XCTAssertEqual(
            copy.asset?.revision,
            apple.revision
        )
        XCTAssertTrue(fixture.confirmations.allSatisfy { $0.from != $0.to })
    }

    @MainActor func testCancellationAndProvenUnwrittenIntentPreserveOrdinaryAccessWithoutSubmitting() async throws {
        for cancelled in [true, false] {
            let fixture = try ImmichArchivePhotoFixture()
            let model = try await fixture.start()
            defer { model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
                fixture.releaseHeld()
            }
            fixture.accept = !cancelled
            fixture.persistFault = cancelled ? .none : .beforeWrite
            fixture.prepare(.archive)
            try await fixture.settle { fixture.confirmationRequests == 1 && !model.immichArchive.busy }
            XCTAssertEqual(fixture.writes, 0)
            XCTAssertEqual(fixture.server.mutationAttempts, 0)
            XCTAssertEqual(fixture.server.record["visibility"].string, "timeline")
            XCTAssertTrue(fixture.journal.immichVisibilityOperations.isEmpty)
            let view = try await fixture.runtime.view()
            if !cancelled {
                XCTAssertEqual(try fixture.journal.contents(), fixture.beforeIntent)
            }
            XCTAssertFalse(view.immichArchiveView.persistenceUncertain)
            XCTAssertTrue(view.canTransfer)
            do {
                let permitted = try await model.ordinaryAccess(ImmichArchiveFixtureServer.key)
                XCTAssertTrue(permitted)
            }
            XCTAssertEqual(fixture.server.authenticationRequests, 0)
        }
    }

    @MainActor func testUnwrittenIntentWithUnavailableReadbackDeniesAllOrdinaryWrites() async throws {
        let fixture = try ImmichArchivePhotoFixture(appleCopy: true)
        let model = try await fixture.start()
        defer {
            model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            fixture.releaseHeld()
        }
        let canonical = try fixture.journal.contents()
        fixture.persistFault = .beforeWrite
        fixture.unavailableReadState = true
        let attempts = fixture.journal.unsettledAttempts
        fixture.prepare(.archive)
        try await fixture.settle {
            !model.immichArchive.busy && model.immichArchive.projection?.persistenceUncertain == true
        }
        let view = try await fixture.runtime.view()
        XCTAssertTrue(view.immichArchiveView.persistenceUncertain)
        XCTAssertFalse(view.canTransfer)
        do {
            let permitted = try await model.ordinaryAccess(ImmichArchiveFixtureServer.key)
            XCTAssertFalse(permitted)
        }
        XCTAssertEqual(fixture.journal.unsettledAttempts, attempts + 1)
        XCTAssertTrue(fixture.journal.immichVisibilityOperations.isEmpty)
        XCTAssertNotNil(fixture.beforeIntent)
        let denied = try fixture.journal.contents()
        let hidden = try await model.fixtureRecord(ImmichArchiveFixtureServer.key)
        XCTAssertNil(hidden.asset)
        for event in try [
            JSONValue.object(["type": .string("refresh"), "permission": .bool(false), "now": .number(1)]),
            .object([
                "type": .string("setFavorite"), "keys": .from(fixture.appleAssets.map(\.key)),
                "expectedApple": .from(fixture.appleAssets.map {
                    AppleFavoriteWitness(isFavorite: $0.isFavorite, key: $0.key, revision: $0.revision)
                }),
                "value": .bool(true),
            ]),
        ] {
            try await fixture.drainNonmutatingCleanup(fixture.runtime.update(event))
        }
        XCTAssertEqual(try fixture.journal.contents(), denied)
        XCTAssertEqual(try fixture.journal.recoveredContents(), canonical)
        XCTAssertTrue(fixture.journal.immichVisibilityOperations.isEmpty)
        XCTAssertEqual(fixture.writes, 0)
        XCTAssertEqual(fixture.server.mutationAttempts, 0)
        XCTAssertEqual(fixture.server.authenticationRequests, 0)
    }

    @MainActor func testLostResponseRestartsInspectOnlyAndExternalLockCannotAcquirePINPermission() async throws {
        let fixture = try ImmichArchivePhotoFixture()
        let model = try await fixture.start()
        defer { model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            fixture.releaseHeld()
        }
        fixture.server.fault = .lostResponse
        fixture.prepare(.archive)
        try await fixture.settle { !model.immichArchive.busy && fixture.journal.immichVisibilityOperations.count == 1 }
        let record = try XCTUnwrap(fixture.journal.immichVisibilityOperations.first)
        XCTAssertEqual(record.outcome, .unknown)
        XCTAssertNil(record.observation)
        model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
        let restarted = try ImmichArchivePhotoFixture(persisted: fixture.journal, sharedServer: fixture.server)
        let fresh = try await restarted.start()
        defer { fresh.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            restarted.releaseHeld()
        }
        restarted.prepare(.timeline)
        try await restarted.settle { !fresh.immichArchive.busy }
        XCTAssertEqual(fixture.server.mutationAttempts, 1)
        XCTAssertEqual(restarted.confirmationRequests, 0)
        fresh.immichArchive.inspect(recordID: record.id, sceneID: ImmichArchivePhotoFixture.sceneID)
        try await restarted.settle {
            !fresh.immichArchive.busy && restarted.journal.immichVisibilityOperations.first?.observation == .archive
        }
        XCTAssertEqual(restarted.journal.immichVisibilityOperations.first?.outcome, .unknown)
        try fixture.server.externallySetVisibility("locked")
        fresh.immichArchive.inspect(recordID: record.id, sceneID: ImmichArchivePhotoFixture.sceneID)
        try await restarted.settle { !fresh.immichArchive.busy }
        XCTAssertEqual(fixture.server.mutationAttempts, 1)
        XCTAssertEqual(fixture.server.authenticationRequests, 0)
        XCTAssertEqual(restarted.journal.immichVisibilityOperations.first?.id, record.id)
        XCTAssertEqual(restarted.journal.immichVisibilityOperations.first?.witnessDigest, record.witnessDigest)
        XCTAssertEqual(restarted.journal.immichVisibilityOperations.first?.outcome, .unknown)
        let view = try await restarted.runtime.view()
        XCTAssertNil(view.immichVisibilityView.history)
        XCTAssertEqual(view.immichLockedView.state, .locked)
    }

    @MainActor func testAmbiguousPersistenceStopsOrdinaryWritesAndExplicitRecoveryOnlyReads() async throws {
        let fixture = try ImmichArchivePhotoFixture(appleCopy: true)
        let model = try await fixture.start()
        defer { model.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            fixture.releaseHeld()
        }
        fixture.persistFault = .afterWrite
        fixture.unavailableReadState = true
        fixture.prepare(.archive)
        try await fixture
            .settle { !model.immichArchive.busy && model.immichArchive.projection?.persistenceUncertain == true }
        let canonical = try fixture.journal.contents()
        let writes = fixture.writes
        for event in try [
            JSONValue.object(["type": .string("refresh"), "permission": .bool(false), "now": .number(1)]),
            .object([
                "type": .string("setFavorite"),
                "keys": .from(fixture.appleAssets.map(\.key)),
                "expectedApple": .from(fixture.appleAssets.map {
                    AppleFavoriteWitness(isFavorite: $0.isFavorite, key: $0.key, revision: $0.revision)
                }),
                "value": .bool(true),
            ]),
        ] {
            try await fixture.drainNonmutatingCleanup(fixture.runtime.update(event))
        }
        XCTAssertEqual(try fixture.journal.contents(), canonical)
        XCTAssertEqual(fixture.writes, writes)
        fixture.persistFault = .none
        fixture.unavailableReadState = false
        model.immichArchive.recover(sceneID: ImmichArchivePhotoFixture.sceneID)
        try await fixture
            .settle { !model.immichArchive.busy && model.immichArchive.projection?.persistenceUncertain == false }
        XCTAssertEqual(fixture.writes, writes)
        XCTAssertEqual(fixture.server.mutationAttempts, 0)
        XCTAssertEqual(fixture.server.authenticationRequests, 0)
        XCTAssertEqual(fixture.journal.immichVisibilityOperations.first?.outcome, .unknown)
    }
}
