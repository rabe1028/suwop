import Foundation
import os
import SuwopShell
@testable import SuwopVRTHost
import XCTest

/// Exercises the exact gate used around URLSessionDataTask creation/resume.
/// The action is an observable local closure; this is component proof, not
/// a claim that a real server or Foundation networking task was exercised.
final class NativeSubmissionGateTests: XCTestCase {
    func testValidPermitExecutesSubmissionActionOnce() throws {
        let gate = NativeSubmissionGate()
        let permit = gate.permit(.epochOnly)
        let submissions = OSAllocatedUnfairLock(initialState: 0)
        try permit.submit { submissions.withLock { $0 += 1 } }
        XCTAssertEqual(submissions.withLock { $0 }, 1)
    }

    func testRevokedPermitNeverExecutesSubmissionAction() {
        let gate = NativeSubmissionGate()
        let permit = gate.permit(.epochOnly)
        gate.invalidate()
        let submissions = OSAllocatedUnfairLock(initialState: 0)
        XCTAssertThrowsError(try permit.submit { submissions.withLock { $0 += 1 } }) { error in
            XCTAssertTrue(error is CancellationError)
        }
        XCTAssertEqual(submissions.withLock { $0 }, 0)
        // Revoking an old permit must leave a newly issued one usable.
        let current = gate.permit(.epochOnly)
        XCTAssertNoThrow(try current.submit { submissions.withLock { $0 += 1 } })
        XCTAssertEqual(submissions.withLock { $0 }, 1)
    }

    func testExpiredPermitNeverExecutesSubmissionActionWithoutAnySleep() {
        let now = ContinuousClock.now
        let gate = NativeSubmissionGate(monotonicNow: { now })
        let permit = gate.permit(for: .zero)
        let submissions = OSAllocatedUnfairLock(initialState: 0)
        XCTAssertThrowsError(try permit.submit { submissions.withLock { $0 += 1 } }) { error in
            XCTAssertTrue(error is CancellationError)
        }
        XCTAssertEqual(submissions.withLock { $0 }, 0)
    }

    func testMonotonicPermitExpiresAtDeadline() throws {
        let deadline = ContinuousClock.now
        let monotonicNow = OSAllocatedUnfairLock(initialState: deadline.advanced(by: .nanoseconds(-1)))
        let gate = NativeSubmissionGate(monotonicNow: { monotonicNow.withLock { $0 } })
        let permit = gate.permit(for: .nanoseconds(1))
        let submissions = OSAllocatedUnfairLock(initialState: 0)
        let submit: @Sendable () -> Void = { submissions.withLock { $0 += 1 } }

        XCTAssertNoThrow(try permit.submit(submit))

        monotonicNow.withLock { $0 = deadline }
        XCTAssertThrowsError(try permit.submit(submit)) { error in
            XCTAssertTrue(error is CancellationError)
        }
        XCTAssertEqual(submissions.withLock { $0 }, 1)
    }

    func testDelayedSubmissionKeepsTheCapturedAcquisitionDeadline() throws {
        let receipt = ContinuousClock.now
        let anchor = receipt.advanced(by: .seconds(-5))
        let initial = try PrivateMediaAcquisition.initialDeadline(anchor: anchor, remainingMilliseconds: 30000)
        let acquisition = try PrivateMediaAcquisition(leaseID: 1, anchor: anchor, remainingMilliseconds: 30000)
        XCTAssertEqual(initial, receipt.advanced(by: .seconds(25)))
        XCTAssertEqual(try acquisition.submissionDeadline(for: 1), initial)

        try acquisition.renew(previousID: 1, successorID: 2, extensionMilliseconds: 10000)
        let deadline = try acquisition.submissionDeadline(for: 2)
        XCTAssertEqual(deadline, initial.advanced(by: .seconds(10)))
        let monotonicNow = OSAllocatedUnfairLock(initialState: deadline.advanced(by: .nanoseconds(-1)))
        let gate = NativeSubmissionGate(monotonicNow: { monotonicNow.withLock { $0 } })
        let permit = gate.permit(.monotonicExpiring(deadline))
        try acquisition.renew(previousID: 2, successorID: 3, extensionMilliseconds: 10000)
        XCTAssertNoThrow(try permit.submit {})
        monotonicNow.withLock { $0 = deadline.advanced(by: .nanoseconds(1)) }
        XCTAssertThrowsError(try permit.submit {})
    }

    @MainActor func testVisibilitySubmissionUsesRemainingWindowAcrossSnapshotDelay() async throws {
        let clock = SubmissionClock()
        let access = ImmichLockedNativeAccess(submissionGate: clock.gate())
        let view = lockedView()
        access.activate(sceneID: "scene")
        access.configure(view: {
            await Task.yield()
            clock.move(to: 4000)
            return view
        })
        let authorization = ImmichVisibilityAuthorization(
            generation: view.generation,
            grantID: "grant",
            operationID: "operation",
            remainingMilliseconds: 10000,
            sceneID: "scene"
        )
        for unixMilliseconds in [Int64.min, Int64.max] {
            clock.move(to: 0)
            let receipt = clock.receipt(unixMilliseconds: unixMilliseconds)
            clock.move(to: 2000)
            let permit = try await access.visibilitySubmission(authorization, receivedAt: receipt)
            assertLockedExpiry(permit, clock: clock)
        }

        clock.move(to: 0)
        let receipt = clock.receipt(unixMilliseconds: Int64.min)
        access.configure(view: {
            clock.move(to: 10000)
            return view
        })
        do {
            _ = try await access.visibilitySubmission(authorization, receivedAt: receipt)
            XCTFail("An expired visibility authorization issued a permit")
        } catch {
            XCTAssertTrue(error is CancellationError)
        }
    }

    @MainActor func testVideoSubmissionKeepsDeadlineFromFirstTimerReceiptAcrossWallJump() throws {
        let clock = SubmissionClock()
        let access = ImmichLockedVideoNativeAccess(submission: clock.gate())
        let view = lockedView()
        access.activate(sceneID: "scene")
        access.receive(view)
        let receipt = clock.receipt(unixMilliseconds: Int64.max)
        clock.move(to: 2000)
        let receiveTimer = { (receipt: ShellOperation.Receipt) in
            access.deadline(
                grantID: "grant",
                generation: view.generation,
                leaseID: view.leaseID,
                deadline: receipt.deadline(remainingMilliseconds: 10000)
            )
        }
        receiveTimer(receipt)
        clock.move(to: 4000)
        receiveTimer(clock.receipt(unixMilliseconds: Int64.min))
        let permit = try access.displaySubmissionPermit()
        assertLockedExpiry(permit, clock: clock)
    }

    private func lockedView() -> ImmichLockedView {
        ImmichLockedView(generation: 1, grantID: "grant", leaseID: 2, sceneID: "scene", state: .open)
    }

    private func assertLockedExpiry(_ permit: NativeSubmissionPermit, clock: SubmissionClock) {
        clock.move(to: 9999)
        XCTAssertNoThrow(try permit.submit {})
        clock.move(to: 10000)
        XCTAssertThrowsError(try permit.submit { XCTFail("Submission ran at the monotonic deadline") }) { error in
            XCTAssertTrue(error is CancellationError)
        }
    }
}

private final class SubmissionClock: Sendable {
    private let start = ContinuousClock.now
    private let elapsed = OSAllocatedUnfairLock(initialState: Int64(0))

    func gate() -> NativeSubmissionGate {
        NativeSubmissionGate(monotonicNow: { self.start + .milliseconds(self.elapsed.withLock { $0 }) })
    }

    func receipt(unixMilliseconds: Int64) -> ShellOperation.Receipt {
        .init(monotonic: start + .milliseconds(elapsed.withLock { $0 }), unixMilliseconds: unixMilliseconds)
    }

    func move(to milliseconds: Int64) {
        elapsed.withLock { $0 = milliseconds }
    }
}
