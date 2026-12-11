import Foundation
@testable import SuwopVRTHost
import XCTest

final class BoundedJoinTests: XCTestCase {
    private enum Failure: Error {
        case timeout
        case worker
    }

    @MainActor func testTimedOutCallerDoesNotCancelTheOriginalWorkerOrHideItsFailure() async throws {
        let started = AsyncStream<CheckedContinuation<Void, Never>>.makeStream()
        let worker = Task<Void, Error> {
            await withCheckedContinuation { started.continuation.yield($0) }
            try Task.checkCancellation()
            throw Failure.worker
        }
        var events = started.stream.makeAsyncIterator()
        let resume = await events.next()
        let join = BoundedJoin(worker, timeout: Failure.timeout)
        do {
            try await join.join(deadline: .now.advanced(by: .milliseconds(5)))
            XCTFail("A bounded join must not wait indefinitely for the original worker")
        } catch Failure.timeout {
            resume?.resume()
        }
        do {
            try await join.join(deadline: .now.advanced(by: .seconds(5)))
            XCTFail("The next join must report the original worker failure")
        } catch Failure.worker {}
    }

    @MainActor func testObservedCompletionAndWaitOnlyDeadlinesKeepTheirDifferentCompletionRules() async throws {
        let beforeCompletion = ContinuousClock.now
        let worker = Task {}
        let strict = BoundedJoin(worker, timeout: Failure.timeout)
        let waitOnly = BoundedJoin(worker, timeout: Failure.timeout, policy: .waitOnly)
        let future = ContinuousClock.now.advanced(by: .seconds(5))
        try await strict.join(deadline: future)
        try await waitOnly.join(deadline: future)
        do {
            try await strict.join(deadline: beforeCompletion)
            XCTFail("A cleanup proof observed after the deadline must time out")
        } catch Failure.timeout {}
        try await waitOnly.join(deadline: beforeCompletion)
    }
}
