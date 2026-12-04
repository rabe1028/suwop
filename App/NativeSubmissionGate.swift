import Foundation
import os
import SuwopShell

/// Serializes local revocation with the native network task's actual submission.
final class NativeSubmissionGate: Sendable {
    enum Kind: Sendable {
        case epochOnly
        case monotonicExpiring(ContinuousClock.Instant)
        case lockedExpiring(AnchoredDeadline)
    }

    struct AnchoredDeadline: Equatable, Sendable {
        let monotonic: ContinuousClock.Instant
        let unixMilliseconds: Int64

        init(unixMilliseconds: Int64, receivedAt receipt: ShellOperation.Receipt, maximumWindow: Duration? = nil) {
            let (remaining, overflow) = unixMilliseconds.subtractingReportingOverflow(receipt.unixMilliseconds)
            let window = Duration.milliseconds(overflow ? 0 : max(0, remaining))
            let duration = maximumWindow.map { max(.zero, min(window, $0)) } ?? window
            monotonic = receipt.monotonic + duration
            self.unixMilliseconds = unixMilliseconds
        }

        func isCurrent(at now: ContinuousClock.Instant) -> Bool {
            now < monotonic
        }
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

    func requireCurrent(_ deadline: AnchoredDeadline) throws {
        guard isMonotonicCurrent(deadline), wallClockNow() < deadline.unixMilliseconds else {
            throw CancellationError()
        }
    }

    func isMonotonicCurrent(_ deadline: AnchoredDeadline) -> Bool {
        deadline.isCurrent(at: monotonicNow())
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
            case let .lockedExpiring(deadline):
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
