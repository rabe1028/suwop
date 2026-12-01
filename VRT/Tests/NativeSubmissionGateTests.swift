import Foundation
import os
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
        let gate = NativeSubmissionGate()
        let permit = gate.permit(deadline: 0)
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
        let permit = gate.permit(.monotonicExpiring(deadline))
        let legacy = gate.permit(deadline: 2000)
        let submissions = OSAllocatedUnfairLock(initialState: 0)
        let submit: @Sendable () -> Void = { submissions.withLock { $0 += 1 } }

        wallClockNow.withLock { $0 = 3000 }
        XCTAssertThrowsError(try legacy.submit {})
        XCTAssertNoThrow(try permit.submit(submit))

        monotonicNow.withLock { $0 = deadline }
        wallClockNow.withLock { $0 = 0 }
        XCTAssertNoThrow(try legacy.submit {})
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
}
