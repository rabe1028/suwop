import Foundation
import os

/// Serializes local revocation with the native network task's actual submission.
final class NativeSubmissionGate: Sendable {
    enum Kind: Sendable {
        case epochOnly
        case monotonicExpiring(ContinuousClock.Instant)
    }

    struct AnchoredDeadline: Equatable, Sendable {
        let monotonic: ContinuousClock.Instant
        let unixMilliseconds: Int64

        init(unixMilliseconds: Int64, monotonic: ContinuousClock.Instant) {
            self.monotonic = monotonic
            self.unixMilliseconds = unixMilliseconds
        }

        func isCurrent(at now: ContinuousClock.Instant) -> Bool {
            now < monotonic
        }
    }

    private let epoch = OSAllocatedUnfairLock(initialState: UUID())
    private let monotonicNow: @Sendable () -> ContinuousClock.Instant

    init(monotonicNow: @escaping @Sendable () -> ContinuousClock.Instant = { ContinuousClock.now }) {
        self.monotonicNow = monotonicNow
    }

    func invalidate() {
        epoch.withLock { $0 = UUID() }
    }

    func requireCurrent(_ deadline: ContinuousClock.Instant) throws {
        guard isCurrent(deadline) else { throw CancellationError() }
    }

    func isCurrent(_ deadline: ContinuousClock.Instant) -> Bool {
        monotonicNow() < deadline
    }

    func permit(for window: Duration) -> NativeSubmissionPermit {
        permit(.monotonicExpiring(monotonicNow() + window))
    }

    func permit(_ kind: Kind) -> NativeSubmissionPermit {
        NativeSubmissionPermit(gate: self, epoch: epoch.withLock { $0 }, kind: kind)
    }

    fileprivate func submit(epoch expected: UUID, kind: Kind, _ action: @Sendable () -> Void) throws {
        try epoch.withLock { current in
            guard current == expected else { throw CancellationError() }
            switch kind {
            case .epochOnly: break
            case let .monotonicExpiring(deadline):
                try requireCurrent(deadline)
            }
            action()
        }
    }
}

struct NativeSubmissionPermit: Sendable {
    fileprivate let gate: NativeSubmissionGate
    fileprivate let epoch: UUID
    fileprivate let kind: NativeSubmissionGate.Kind

    func submit(_ action: @Sendable () -> Void) throws {
        try gate.submit(epoch: epoch, kind: kind, action)
    }
}
