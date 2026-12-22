import Foundation
import os
import Photos
import SuwopShell
@testable import SuwopVRTHost
import XCTest

/// Production admission and submission fence with a counter instead of PhotoKit.
/// Actual folder mutations remain the separate generated PhotoKit acceptance.
final class CollectionSubmissionTests: XCTestCase {
    func testOriginalLookupIncludesEveryVisibleBurstMemberLikeTheScan() {
        for options in [AppleScanCursor.identifierOptions(), AppleScanCursor.options()] {
            XCTAssertTrue(options.includeAllBurstAssets)
            XCTAssertFalse(options.includeHiddenAssets)
        }
    }

    @MainActor func testCollectionEffectRejectsStaleContextBeforeNativeLookup() async throws {
        let shell = try AppleShell()
        let context = shell.beginWorkflow()
        shell.invalidateContentPresentations()
        let operation = try JSONValue.object(["type": .string("appleCollectionEdit"), "data": .object([:])])
            .decode(ShellOperation.self)
        do {
            _ = try await shell.execute(operation, context: context)
            XCTFail("stale native collection effect must be rejected")
        } catch is CancellationError {
            // Cancellation must occur before decoding or looking up a collection.
        }
    }

    @MainActor func testObservedChangeAfterAdmissionPreventsActualSubmission() throws {
        let shell = try AppleShell()
        let permit = try NativeMutationSubmission.permit(
            context: shell.beginWorkflow(), owner: shell.presentationEpoch, gate: shell.amazonSubmission
        )
        shell.invalidateContentPresentations()
        let submitted = OSAllocatedUnfairLock(initialState: false)
        XCTAssertThrowsError(try permit.submit { submitted.withLock { $0 = true } })
        XCTAssertFalse(submitted.withLock { $0 })
    }

    @MainActor func testCurrentCollectionContextCanSubmitAndForeignOwnerCannot() throws {
        let epoch = ContentPresentationEpoch()
        let gate = NativeSubmissionGate()
        let permit = try NativeMutationSubmission.permit(context: epoch.beginWorkflow(), owner: epoch, gate: gate)
        let submitted = OSAllocatedUnfairLock(initialState: 0)
        try permit.submit { submitted.withLock { $0 += 1 } }
        XCTAssertEqual(submitted.withLock { $0 }, 1)
        XCTAssertThrowsError(try NativeMutationSubmission.permit(
            context: epoch.beginWorkflow(), owner: ContentPresentationEpoch(), gate: gate
        ))
    }
}

final class AppleWriteSubmissionTests: XCTestCase {
    @MainActor func testFavoriteRefetchRejectsAStaleMemberBeforeAnyWrite() async throws {
        let first = photo("first")
        let second = photo("second")
        let expected = [first, second].map {
            AppleFavoriteWitness(isFavorite: $0.isFavorite, key: $0.key, revision: $0.revision)
        }
        var changed = second
        changed.isFavorite = true
        try await assertChange(
            expected: true, before: [first, changed], inBlock: [first, second]
        ) { observed in
            try .object(["type": .string("favorite"), "expected": .from(expected), "observed": .from(observed)])
        }
        try await assertChange(
            expected: false, before: [first, second], inBlock: [first, changed]
        ) { observed in
            try .object(["type": .string("favorite"), "expected": .from(expected), "observed": .from(observed)])
        }
    }

    @MainActor func testAlbumRefetchRejectsStaleMembershipAndMissingObjects() async throws {
        let key = photo("first").key
        let album = AlbumKey(provider: .apple, scope: key.scope, albumID: "album")
        for expectedMember in [false, true] {
            let matches = AlbumFacts(
                album: album,
                members: [AppleAlbumMemberObservation(isMember: expectedMember, key: key)]
            )
            let stale = AlbumFacts(
                album: album,
                members: [AppleAlbumMemberObservation(isMember: !expectedMember, key: key)]
            )
            for (facts, accepted) in [
                (matches, true), (stale, false), (AlbumFacts(album: nil, members: matches.members), false),
                (AlbumFacts(album: album, members: []), false),
            ] {
                try await assertChange(expected: accepted, before: matches, inBlock: facts) { observed in
                    try .object([
                        "type": .string("albumMembership"), "album": .from(album),
                        "observedAlbum": .from(observed.album),
                        "keys": .from([key]),
                        "expectedMembership": .from(expectedMember ? AlbumMembershipExpectation.present : .absent),
                        "observed": .from(observed.members),
                    ])
                }
            }
        }
    }

    private struct AlbumFacts: Sendable {
        let album: AlbumKey?
        let members: [AppleAlbumMemberObservation]
    }

    private func photo(_ id: String) -> StoredAsset {
        StoredAsset(
            appleVisibility: .visible,
            key: AssetKey(provider: .apple, scope: "fixture", assetID: id),
            name: "photo.jpg",
            revision: "seen",
            resources: []
        )
    }

    @MainActor private func assertChange<Facts: Sendable>(
        expected: Bool, before: Facts, inBlock: Facts, check: @escaping @Sendable (Facts) throws -> JSONValue
    ) async throws {
        let facts = OSAllocatedUnfairLock(initialState: before)
        let events = OSAllocatedUnfairLock(initialState: [String]())
        do {
            try await ApplePhotosStore.performWitnessedChange {
                events.withLock { $0.append("refetch") }
                return try ((), check(facts.withLock { $0 }))
            } apply: { _ in
                events.withLock { $0.append("write") }
            } submit: { changes, completion in
                events.withLock { $0.append("submit") }
                facts.withLock { $0 = inBlock }
                changes()
                events.withLock { $0.append("complete") }
                completion(true, nil)
            }
            XCTAssertTrue(expected, "stale mutation must return an error")
        } catch {
            XCTAssertFalse(expected, "current mutation failed: \(error)")
            XCTAssertTrue(error.localizedDescription.contains("一覧を更新"), "unexpected error: \(error)")
        }
        XCTAssertEqual(
            events.withLock { $0 },
            expected ? ["submit", "refetch", "write", "complete"] : ["submit", "refetch", "complete"]
        )
    }
}

final class CloudIndexBudgetTests: XCTestCase {
    func testSpaceReserveAndSystemPressure() {
        let minimum = CloudIndexBudget.reserve
        XCTAssertFalse(CloudIndexBudget.permits(free: nil, opportunistic: .max))
        XCTAssertFalse(CloudIndexBudget.permits(free: minimum, opportunistic: .max))
        XCTAssertFalse(CloudIndexBudget.permits(free: minimum + 1, opportunistic: 0))
        XCTAssertTrue(CloudIndexBudget.permits(free: minimum + 1, opportunistic: nil))
        XCTAssertTrue(CloudIndexBudget.permits(free: minimum + 1, opportunistic: .max))
    }

    func testLowSpaceDefersThenResumes() async throws {
        let blocked = try await CloudIndexBudget.run(check: { false }, read: {
            XCTFail("No network request is permitted under pressure")
            return true
        })
        XCTAssertFalse(blocked)
        let resumed = try await CloudIndexBudget.run(check: { true }, read: { true })
        XCTAssertTrue(resumed)
    }

    func testPressureDuringLongDownloadCancelsRead() async throws {
        let reading = OSAllocatedUnfairLock(initialState: false)
        let cancelled = OSAllocatedUnfairLock(initialState: false)
        let advanced = try await CloudIndexBudget.run(
            check: { reading.withLock { !$0 } }, interval: .milliseconds(10), read: {
                reading.withLock { $0 = true }
                defer { cancelled.withLock { $0 = Task.isCancelled } }
                try await Task.sleep(for: .seconds(5))
                return true
            }
        )
        XCTAssertFalse(advanced)
        XCTAssertTrue(cancelled.withLock { $0 })
    }
}

final class CloudOriginalRetryTests: XCTestCase {
    private let transient = NSError(domain: PHPhotosErrorDomain, code: PHPhotosError.Code.networkError.rawValue)

    func testOneTransientFailureRecoversWithoutReplayingOtherResources() async throws {
        var calls = [Int]()
        for ordinal in 0 ... 1 {
            let result = try await ApplePhotosStore.retryCloudRead(network: true, delay: .zero) {
                calls.append(ordinal)
                if calls.count == 2 {
                    throw transient
                }
                return ordinal
            }
            XCTAssertEqual(result, ordinal)
        }
        XCTAssertEqual(calls, [0, 1, 1])
    }

    func testOnlyOptedInTransientReadsRetryAndStopAfterTwoAttempts() async {
        for (network, failure, limit) in [
            (true, transient, 2), (false, transient, 1),
            (true, NSError(domain: PHPhotosErrorDomain, code: PHPhotosError.Code.userCancelled.rawValue), 1),
            (true, NSError(domain: NSCocoaErrorDomain, code: transient.code), 1),
        ] {
            var count = 0
            do {
                try await ApplePhotosStore.retryCloudRead(network: network, delay: .zero) {
                    count += 1
                    throw failure
                }
                XCTFail("Expected the read error")
            } catch {
                XCTAssertEqual(error as NSError, failure)
            }
            XCTAssertEqual(count, limit)
        }
    }
}

final class CloudIndexWindowTests: XCTestCase {
    private let ample = CloudIndexBudget.Capacity(free: .max, opportunistic: .max)
    private let batch = CloudIndexWindow.batch

    func testPairDoesNotStraddleBatchAndWallTimeAloneCannotResume() async throws {
        let window = CloudIndexWindow()
        let now = ContinuousClock.now
        try await window.admit([batch - 10], capacity: ample, now: now)
        do {
            try await window.admit([6, 5], capacity: ample, now: now)
            XCTFail("RAW + JPEG must fit together")
        } catch CloudIndexWindow.Hold.cooldown {}
        let cooling = await window.hold(capacity: ample, now: now + .seconds(59))
        XCTAssertEqual(cooling, .cooldown)
        let tight = CloudIndexBudget.Capacity(free: CloudIndexBudget.reserve + batch, opportunistic: nil)
        let after = now + .seconds(61)
        let paused = await window.hold(capacity: tight, now: after)
        XCTAssertEqual(paused, .space)
        try await window.admit([6, 5], capacity: ample, now: after)
    }

    func testUnknownAndLargeResourcesRequireIsolatedAllowance() async throws {
        for sizes: [Int?] in [[nil, 10], [batch + 1], [0, batch], [.max, 1]] {
            let window = CloudIndexWindow()
            let tight = CloudIndexBudget.Capacity(free: CloudIndexBudget.reserve + batch + 1, opportunistic: nil)
            do {
                try await window.admit(sizes, capacity: tight)
                XCTFail("Never treat unknown or overflowing size as free")
            } catch CloudIndexWindow.Hold.oversized {}
            try await window.admit([1], capacity: tight)
        }
        for sizes: [Int?] in [[nil], [batch + 1]] {
            let window = CloudIndexWindow()
            try await window.admit(sizes, capacity: ample)
            let hold = await window.hold(capacity: ample)
            XCTAssertEqual(hold, .cooldown)
        }
    }

    @MainActor func testPressureOnlyBlocksCloudAndRecoveryChecksLocalFirst() async throws {
        let index = AutomaticIndex()
        let log = OSAllocatedUnfairLock(initialState: [Bool]())
        let blocked = CloudIndexBudget.Capacity(free: .max, opportunistic: 0)
        let clear = ample
        let page: @MainActor @Sendable (Bool) async throws -> Bool = { network in
            log.withLock { $0.append(network) }
            XCTAssertEqual(CloudIndexWindow.current != nil, network)
            return network
        }
        _ = try await index.step(network: true, capacity: { blocked }, page: page)
        XCTAssertEqual(log.withLock { $0 }, [false])
        XCTAssertEqual(index.status, "iCloudは空き容量待ち")
        _ = try await index.step(network: false, capacity: { clear }, page: page)
        XCTAssertNil(index.status)
        _ = try await index.step(network: true, capacity: { clear }, page: page)
        XCTAssertEqual(log.withLock { $0 }, [false, false, false, true])
        _ = try await index.step(network: true, capacity: { clear }, page: { network in
            XCTAssertFalse(network)
            return true
        })
        XCTAssertNil(CloudIndexWindow.current)
    }

    @MainActor func testLongLocalSweepSharesTurnsAndContinuesDuringCooldown() async throws {
        let index = AutomaticIndex()
        let clear = ample
        let log = OSAllocatedUnfairLock(initialState: [Bool]())
        for _ in 0 ..< 10 {
            let delay = try await index.step(network: true, capacity: { clear }, page: { network in
                log.withLock { $0.append(network) }
                if network {
                    let window = try XCTUnwrap(CloudIndexWindow.current)
                    try await window.admit([CloudIndexWindow.batch], capacity: clear)
                }
                return true
            })
            XCTAssertLessThanOrEqual(delay, .seconds(2))
        }
        XCTAssertEqual(log.withLock { $0 }, [false, false, false, false, true, false, false, false, false, false])
    }
}
