import Foundation

@MainActor final class BoundedJoin<WorkFailure: Error> {
    enum DeadlinePolicy {
        case observedCompletion
        case waitOnly
    }

    private struct Waiter {
        let deadline: ContinuousClock.Instant
        let continuation: CheckedContinuation<Void, Error>
    }

    private let task: Task<Void, WorkFailure>
    private let timeoutError: any Error
    private let policy: DeadlinePolicy
    private var waiters: [UUID: Waiter] = [:]
    private var completion: (result: Result<Void, WorkFailure>, at: ContinuousClock.Instant)?

    init(_ task: Task<Void, WorkFailure>, timeout: any Error, policy: DeadlinePolicy = .observedCompletion) {
        self.task = task
        timeoutError = timeout
        self.policy = policy
        Task { @MainActor [weak self] in
            let result = await task.result
            self?.didComplete(result)
        }
    }

    func cancel() {
        task.cancel()
    }

    func join(deadline: ContinuousClock.Instant) async throws {
        if let completion {
            guard policy == .waitOnly || completion.at <= deadline else { throw timeoutError }
            return try completion.result.get()
        }
        guard ContinuousClock.now < deadline else { throw timeoutError }
        let id = UUID()
        let timeout = Task { @MainActor [weak self] in
            do { try await ContinuousClock().sleep(until: deadline) } catch { return }
            guard let self else { return }
            waiters.removeValue(forKey: id)?.continuation.resume(throwing: timeoutError)
        }
        defer { timeout.cancel() }
        try await withCheckedThrowingContinuation {
            waiters[id] = Waiter(deadline: deadline, continuation: $0)
        }
    }

    private func didComplete(_ result: Result<Void, WorkFailure>) {
        let now = ContinuousClock.now
        completion = (result, now)
        let pending = waiters.values
        waiters.removeAll()
        for waiter in pending {
            if policy == .waitOnly || now <= waiter.deadline {
                waiter.continuation.resume(with: result)
            } else {
                waiter.continuation.resume(throwing: timeoutError)
            }
        }
    }
}
