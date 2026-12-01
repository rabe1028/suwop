import Foundation
import os

/// Serializes local revocation with the native network task's actual submission.
final class NativeSubmissionGate: Sendable {
    enum Kind: Sendable {
        case epochOnly
        case monotonicExpiring(ContinuousClock.Instant)
        case wallClockExpiring(Int64)
    }

    private let epoch = OSAllocatedUnfairLock(initialState: UUID())
    private let monotonicNow: @Sendable () -> ContinuousClock.Instant
    private let wallClockNow: @Sendable () -> Int64

    init(
        monotonicNow: @escaping @Sendable () -> ContinuousClock.Instant = { ContinuousClock.now },
        wallClockNow: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) }
    ) {
        self.monotonicNow = monotonicNow
        self.wallClockNow = wallClockNow
    }

    func invalidate() {
        epoch.withLock { $0 = UUID() }
    }

    func permit(deadline: Int64) -> NativeSubmissionPermit {
        permit(.wallClockExpiring(deadline))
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
                guard monotonicNow() < deadline else { throw CancellationError() }
            case let .wallClockExpiring(deadline):
                guard wallClockNow() < deadline else { throw CancellationError() }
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
