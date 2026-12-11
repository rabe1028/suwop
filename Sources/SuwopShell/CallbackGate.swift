import Foundation

// Legacy native callbacks cross executors. NSLock guards registration, completion and pending work.
// swiftlint:disable:next no_force_sendable
public final class CallbackGate<Payload: Sendable>: @unchecked Sendable {
    enum Completion {
        case waitingConsumer
        case retainAndCancelOnFailure
    }

    private let lock = NSLock()
    private let cancelRequest: @Sendable (Int32) -> Void
    private let completion: Completion
    private var continuation: CheckedContinuation<Payload, Error>?
    private var requestID: Int32?
    private var result: Result<Payload, Error>?
    private var cancelled = false

    public convenience init(cancelRequest: @escaping @Sendable (Int32) -> Void) {
        self.init(completion: .waitingConsumer, cancelRequest: cancelRequest)
    }

    init(completion: Completion, cancelRequest: @escaping @Sendable (Int32) -> Void) {
        self.cancelRequest = cancelRequest
        self.completion = completion
    }

    public func install(_ continuation: CheckedContinuation<Payload, Error>) {
        lock.lock()
        let completed = cancelled ? .failure(CancellationError()) : result
        if completed == nil {
            self.continuation = continuation
        }
        lock.unlock()
        if let completed {
            continuation.resume(with: completed)
        }
    }

    public func setRequest(_ id: Int32) {
        lock.lock()
        requestID = id
        let stop = cancelled || failed
        lock.unlock()
        if stop {
            cancelRequest(id)
        }
    }

    public func finish(_ result: Result<Payload, Error>) {
        finish { result }
    }

    func finish(_ complete: () -> Result<Payload, Error>) {
        lock.lock()
        guard result == nil, !cancelled else {
            lock.unlock()
            return
        }
        let completed = complete()
        if completion == .retainAndCancelOnFailure {
            result = completed
        }
        let waiting = continuation
        continuation = nil
        let stop = failed ? requestID : nil
        lock.unlock()
        if let stop {
            cancelRequest(stop)
        }
        waiting?.resume(with: completed)
    }

    public func cancel() {
        lock.lock()
        cancelled = true
        let waiting = continuation
        continuation = nil
        let id = requestID
        lock.unlock()
        if let id {
            cancelRequest(id)
        }
        waiting?.resume(throwing: CancellationError())
    }

    func withPending(_ work: () throws -> Void) rethrows {
        lock.lock()
        defer { lock.unlock() }
        if result == nil, !cancelled {
            try work()
        }
    }

    private var failed: Bool {
        if case .failure? = result {
            return true
        }
        return false
    }
}
