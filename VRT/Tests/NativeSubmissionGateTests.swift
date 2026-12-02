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

    func testMonotonicPermitIgnoresWallClockJumpsAndExpiresAtDeadline() throws {
        let deadline = ContinuousClock.now
        let monotonicNow = OSAllocatedUnfairLock(initialState: deadline.advanced(by: .nanoseconds(-1)))
        let wallClockNow = OSAllocatedUnfairLock(initialState: Int64(1000))
        let gate = NativeSubmissionGate(
            monotonicNow: { monotonicNow.withLock { $0 } },
            wallClockNow: { wallClockNow.withLock { $0 } }
        )
        let permit = gate.permit(for: .nanoseconds(1))
        let submissions = OSAllocatedUnfairLock(initialState: 0)
        let submit: @Sendable () -> Void = { submissions.withLock { $0 += 1 } }

        wallClockNow.withLock { $0 = 3000 }
        XCTAssertNoThrow(try permit.submit(submit))

        monotonicNow.withLock { $0 = deadline }
        wallClockNow.withLock { $0 = 0 }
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

    @MainActor func testVisibilitySubmissionKeepsDeadlineAcrossSnapshotDelayAndWallJump() async throws {
        let clock = SubmissionClock()
        let access = ImmichLockedNativeAccess(submissionGate: clock.gate())
        let view = lockedView()
        let receipt = clock.receipt()
        clock.move(to: 2000, wallOffset: -60000)
        access.activate(sceneID: "scene")
        access.configure(view: {
            await Task.yield()
            clock.move(to: 4000, wallOffset: -60000)
            return view
        })
        let permit = try await access.visibilitySubmission(ImmichVisibilityAuthorization(
            deadlineUnixMilliseconds: clock.wallStart + 10000,
            generation: view.generation,
            grantID: "grant",
            operationID: "operation",
            sceneID: "scene"
        ), receivedAt: receipt)
        assertLockedExpiry(permit, clock: clock, wallDeadline: 10000)
    }

    @MainActor func testVideoSubmissionKeepsDeadlineFromFirstTimerReceiptAcrossWallJump() throws {
        let clock = SubmissionClock()
        let access = ImmichLockedVideoNativeAccess(submission: clock.gate())
        let view = lockedView()
        access.activate(sceneID: "scene")
        access.receive(view)
        let receipt = clock.receipt()
        clock.move(to: 2000, wallOffset: -60000)
        let receiveTimer = { (receipt: ShellOperation.Receipt) in
            access.deadline(
                grantID: "grant",
                generation: view.generation,
                leaseID: view.leaseID,
                deadline: .init(
                    unixMilliseconds: clock.wallStart + 20000, receivedAt: receipt, maximumWindow: .seconds(10)
                )
            )
        }
        receiveTimer(receipt)
        clock.move(to: 4000, wallOffset: -60000)
        receiveTimer(clock.receipt())
        let permit = try access.displaySubmissionPermit()
        assertLockedExpiry(permit, clock: clock, wallDeadline: 20000)
    }

    private func lockedView() -> ImmichLockedView {
        ImmichLockedView(generation: 1, grantID: "grant", leaseID: 2, sceneID: "scene", state: .open)
    }

    private func assertLockedExpiry(_ permit: NativeSubmissionPermit, clock: SubmissionClock, wallDeadline: Int64) {
        clock.move(to: 9999, wallOffset: -60000)
        XCTAssertNoThrow(try permit.submit {})
        clock.move(to: 9999, wallOffset: wallDeadline - 9999)
        XCTAssertThrowsError(try permit.submit { XCTFail("Submission ran at the Unix deadline") }) { error in
            XCTAssertTrue(error is CancellationError)
        }
        clock.move(to: 10000, wallOffset: -60000)
        XCTAssertThrowsError(try permit.submit { XCTFail("Submission ran at the monotonic deadline") }) { error in
            XCTAssertTrue(error is CancellationError)
        }
    }
}

private final class SubmissionClock: Sendable {
    private let start = ContinuousClock.now
    let wallStart = Int64(Date().timeIntervalSince1970 * 1000)
    private let elapsed = OSAllocatedUnfairLock(initialState: (monotonic: Int64(0), wall: Int64(0)))

    func gate() -> NativeSubmissionGate {
        NativeSubmissionGate(
            monotonicNow: { self.start + .milliseconds(self.elapsed.withLock { $0.monotonic }) },
            wallClockNow: { self.wallStart + self.elapsed.withLock { $0.wall } }
        )
    }

    func receipt() -> ShellOperation.Receipt {
        elapsed.withLock {
            .init(monotonic: start + .milliseconds($0.monotonic), unixMilliseconds: wallStart + $0.wall)
        }
    }

    func move(to milliseconds: Int64, wallOffset: Int64) {
        elapsed.withLock { $0 = (milliseconds, milliseconds + wallOffset) }
    }
}
