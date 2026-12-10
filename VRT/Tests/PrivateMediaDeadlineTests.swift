import AVFoundation
import Foundation
import os
import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class PrivateMediaDeadlineTests: XCTestCase {
    func testQuoteCommitUsesTheOriginalMonotonicDeadlineForBothMediaKinds() throws {
        for kind in LockedMediaKind.allCases {
            let clock = DeadlineClock()
            let commits = try quoteCommits(kind: kind, clock: clock)
            clock.move(to: 999, wallOffset: 60000)
            XCTAssertNoThrow(try commits.valid(), "\(kind)")
            clock.move(to: 1000, wallOffset: -60000)
            XCTAssertThrowsError(try commits.expired(), "\(kind)") { XCTAssertTrue($0 is CancellationError) }
        }
    }

    func testVideoAppendIgnoresWallJumpsAndWritesNothingAtExpiry() throws {
        let clock = DeadlineClock()
        let files = try videoFiles(clock)
        let deadline = clock.deadline()
        let quote = try files.inspect(binding: PrivateVideoBinding(videoPending()), freshnessDeadline: deadline)
        try files.commit(quote: quote, budget: videoBudget(quote))
        let acquisition = try PrivateVideoAcquisition(
            leaseID: 1, anchor: clock.monotonicNow(), remainingMilliseconds: 1000, monotonicNow: clock.monotonicNow
        )

        clock.move(to: 999, wallOffset: 60000)
        XCTAssertNoThrow(try files.append(Data([1]), quote: quote, acquisition: acquisition))
        clock.move(to: 1000, wallOffset: -60000)
        XCTAssertThrowsError(try files.append(Data([2]), quote: quote, acquisition: acquisition)) {
            XCTAssertTrue($0 is CancellationError)
        }
        XCTAssertEqual(try Data(contentsOf: files.finish(quote: quote)), Data([1]))
    }

    func testLiveInspectionIgnoresForwardJumpBeforeAllocating() throws {
        let clock = DeadlineClock()
        let files = try liveFiles(clock)
        let deadline = clock.deadline()
        clock.move(to: 999, wallOffset: 60000)
        let quote = try files.inspect(
            binding: PrivateLiveBinding(livePending()).files,
            owner: liveOwner(),
            deadline: deadline
        )
        XCTAssertTrue(files.retainedForTesting(owner: quote.owner))
    }

    func testLiveInspectionDoesNotAllocateAfterDelayedEffectExpires() throws {
        let clock = DeadlineClock()
        let files = try liveFiles(clock) { _ in
            XCTFail("An expired inspection measured storage")
            return 1_000_000_000
        }
        let deadline = clock.deadline()
        clock.move(to: 1000, wallOffset: -60000)
        let owner = liveOwner()
        XCTAssertThrowsError(try files.inspect(
            binding: PrivateLiveBinding(livePending()).files, owner: owner, deadline: deadline
        )) { XCTAssertTrue($0 is CancellationError) }
        XCTAssertFalse(files.retainedForTesting(owner: owner))
    }

    func testLiveInspectionCleansUpWhenDeadlineExpiresDuringMeasurement() throws {
        let clock = DeadlineClock()
        let files = try liveFiles(clock) { _ in
            clock.move(to: 1000, wallOffset: -60000)
            return 1_000_000_000
        }
        let owner = liveOwner()
        XCTAssertThrowsError(try files.inspect(
            binding: PrivateLiveBinding(livePending()).files, owner: owner, deadline: clock.deadline()
        )) { XCTAssertTrue($0 is CancellationError) }
        XCTAssertFalse(files.retainedForTesting(owner: owner))
    }

    @MainActor func testVideoAttachUsesFirstTimerReceiptEvenAfterWallJumps() throws {
        let clock = DeadlineClock()
        let pending = videoPending()
        let manager = ImmichLockedVideoNativeAccess(
            consumerRegistry: PrivateMediaConsumerRegistry(),
            submission: NativeSubmissionGate(monotonicNow: clock.monotonicNow)
        )
        manager.activate(sceneID: pending.sceneID)
        manager.expect(requestID: pending.requestID)
        manager.receive(ImmichLockedView(
            generation: pending.generation,
            grantID: pending.grantID,
            leaseID: 2,
            sceneID: pending.sceneID,
            state: .open,
            videoPending: pending
        ))
        let files = try videoFiles(clock)
        let deadline = clock.deadline()
        let quote = try files.inspect(binding: PrivateVideoBinding(pending), freshnessDeadline: deadline)
        let asset = try AVURLAsset(url: XCTUnwrap(files.stateForTesting(leaseID: quote.leaseID)?.url))
        let access = ImmichLockedVideoAccess(pending: pending, stagedID: quote.leaseID)
        manager.stages[access.stagedID] = .init(
            quote: quote, url: asset.url, mimeType: nil, asset: asset, publishedLeaseID: 1
        )
        manager.currentAccess = access
        let attachment = ImmichLockedVideoNativeAccess.Attachment(asset: asset, access: access, epoch: manager.epoch)
        defer { manager.invalidate() }

        clock.move(to: 500, wallOffset: -60000)
        manager.deadline(
            grantID: pending.grantID,
            generation: pending.generation,
            leaseID: 2,
            deadline: deadline.monotonic
        )
        manager.deadline(
            grantID: pending.grantID,
            generation: pending.generation,
            leaseID: 2,
            deadline: clock.deadline().monotonic
        )
        var attached = 0
        clock.move(to: 999, wallOffset: 60000)
        XCTAssertNoThrow(try manager.attach(attachment, ownerCurrent: { true }, action: { attached += 1 }))
        clock.move(to: 1000, wallOffset: -60000)
        XCTAssertThrowsError(try manager.attach(attachment, ownerCurrent: { true }, action: { attached += 1 })) {
            XCTAssertTrue($0 is CancellationError)
        }
        XCTAssertEqual(attached, 1)
    }

    @MainActor func testLiveDisplayRemainsCurrentUntilFirstTimerReceiptExpires() throws {
        let clock = DeadlineClock()
        let pending = livePending()
        let manager = ImmichLockedLiveNativeAccess(
            consumers: PrivateMediaConsumerRegistry(), monotonicNow: clock.monotonicNow
        )
        manager.activate(sceneID: pending.sceneID)
        try manager.expect(requestID: pending.requestID, targetSize: CGSize(width: 1, height: 1))
        let owner = try manager.owner(pending)
        let publication = ImmichLockedLivePublication(
            expectedAcquisitionLeaseID: 1,
            pairLeaseID: "pair",
            pending: pending,
            preparedID: "prepared",
            publicationID: UUID().uuidString
        )
        owner.publication = publication
        manager.receive(ImmichLockedView(
            generation: pending.generation,
            grantID: pending.grantID,
            leaseID: 2,
            live: publication,
            sceneID: pending.sceneID,
            state: .open
        ))
        defer {
            manager.displayExpiry?.cancel()
            manager.invalidate()
        }
        let deadline = clock.deadline()
        clock.move(to: 500, wallOffset: -60000)
        manager.deadline(
            grantID: pending.grantID,
            generation: pending.generation,
            leaseID: 2,
            deadline: deadline.monotonic
        )
        manager.deadline(
            grantID: pending.grantID,
            generation: pending.generation,
            leaseID: 2,
            deadline: clock.deadline().monotonic
        )

        clock.move(to: 999, wallOffset: 60000)
        XCTAssertTrue(manager.displayCurrent(publication))
        clock.move(to: 1000, wallOffset: -60000)
        XCTAssertFalse(manager.displayCurrent(publication))
    }

    private func quoteCommits(
        kind: LockedMediaKind, clock: DeadlineClock
    ) throws -> (valid: () throws -> Void, expired: () throws -> Void) {
        let deadline = clock.deadline()
        switch kind {
        case .video:
            let files = try videoFiles(clock)
            let binding = PrivateVideoBinding(videoPending())
            let valid = try files.inspect(binding: binding, freshnessDeadline: deadline)
            let expired = try files.inspect(binding: binding, freshnessDeadline: deadline)
            let budget = videoBudget(valid)
            return (
                { try files.commit(quote: valid, budget: budget) },
                { try files.commit(quote: expired, budget: budget) }
            )
        case .live:
            let files = try liveFiles(clock)
            let binding = PrivateLiveBinding(livePending()).files
            let valid = try files.inspect(binding: binding, owner: liveOwner(), deadline: deadline)
            let expired = try files.inspect(binding: binding, owner: liveOwner(), deadline: deadline)
            let acquisition = try PrivateMediaAcquisition(leaseID: 1, anchor: .now, remainingMilliseconds: 10000)
            let contract = PrivateLiveFiles.Contract(
                totalReceived: 2,
                diskCeiling: 2 * valid.volume.allocationUnitBytes,
                headroom: 0,
                members: [
                    .init(role: .parent, maximum: 1, mode: .fullUpfront),
                    .init(role: .motion, maximum: 1, mode: .fullUpfront),
                ],
                representations: []
            )
            return (
                { try files.commit(quote: valid, contract: contract, acquisition: acquisition) },
                { try files.commit(quote: expired, contract: contract, acquisition: acquisition) }
            )
        }
    }

    private func root() -> URL {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        addTeardownBlock { try FileManager.default.removeItem(at: root) }
        return root
    }

    private func videoFiles(_ clock: DeadlineClock) throws -> PrivateVideoFiles {
        try PrivateVideoFiles(testingRoot: root(), monotonicNow: clock.monotonicNow) { _ in 1_000_000_000 }
    }

    private func liveFiles(
        _ clock: DeadlineClock,
        availableBytes: @escaping @Sendable (PrivateVideoVolume.Measurement) throws -> Int64 = { _ in 1_000_000_000 }
    ) throws -> PrivateLiveFiles {
        try PrivateLiveFiles(
            testingRoot: root(), ledger: .init(), monotonicNow: clock.monotonicNow, availableBytes: availableBytes
        )
    }

    private func videoBudget(_ quote: PrivateVideoFiles.Quote) -> PrivateVideoAllocation.Budget {
        .init(maximum: 2, minimumRemaining: 0, unit: quote.volume.allocationUnitBytes)
    }

    private func videoPending() -> ImmichLockedVideoPending {
        .init(
            entryID: "entry",
            generation: 1,
            grantID: "grant",
            key: key("video"),
            phase: .checking,
            requestID: "request",
            sceneID: "scene"
        )
    }

    private func livePending() -> ImmichLockedLivePending {
        .init(
            generation: 1,
            grantID: "grant",
            motionKey: key("motion"),
            parentKey: key("parent"),
            phase: .checking,
            planID: "plan",
            requestID: "request",
            sceneID: "scene"
        )
    }

    private func key(_ id: String) -> AssetKey {
        .init(provider: .immich, scope: "deadline-fixture", assetID: id)
    }

    private func liveOwner() -> PrivateLiveOwner {
        .init(id: UUID(), epoch: UUID())
    }
}

extension NativeSubmissionGate.AnchoredDeadline {
    static func testDeadline(afterMilliseconds: Int64 = 10000) -> Self {
        let receipt = ShellOperation.Receipt()
        return .init(
            unixMilliseconds: receipt.unixMilliseconds + afterMilliseconds,
            monotonic: receipt.deadline(remainingMilliseconds: afterMilliseconds)
        )
    }
}

private final class DeadlineClock: Sendable {
    private let start = ShellOperation.Receipt()
    private let elapsed = OSAllocatedUnfairLock(initialState: (monotonic: Int64(0), wall: Int64(0)))

    func move(to milliseconds: Int64, wallOffset: Int64) {
        elapsed.withLock { $0 = (milliseconds, milliseconds + wallOffset) }
    }

    func monotonicNow() -> ContinuousClock.Instant {
        receipt().monotonic
    }

    func deadline() -> NativeSubmissionGate.AnchoredDeadline {
        let receipt = receipt()
        return .init(
            unixMilliseconds: receipt.unixMilliseconds + 1000, monotonic: receipt.deadline(remainingMilliseconds: 1000)
        )
    }

    private func receipt() -> ShellOperation.Receipt {
        elapsed.withLock {
            .init(
                monotonic: start.monotonic + .milliseconds($0.monotonic),
                unixMilliseconds: start.unixMilliseconds + $0.wall
            )
        }
    }
}
