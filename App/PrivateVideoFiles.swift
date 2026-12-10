import Foundation
import os
import SuwopShell

/// Owns only the dedicated, backup-excluded private VIDEO namespace.
/// Callers must JOIN downloader/preparation/player consumers before exact release.
final class PrivateVideoFiles: Sendable {
    private static let factory = PrivateVideoFileFactory()
    static var shared: Result<PrivateVideoFiles, any Error> {
        Result { try factory.get() }
    }

    struct Quote: Sendable {
        let binding: PrivateVideoBinding
        let leaseID: String
        let nonce: String
        let freshness: NativeSubmissionGate.AnchoredDeadline
        let volume: PrivateVideoVolume.Measurement
    }

    private enum Role: Sendable { case original }
    private typealias Files = PrivateMediaFiles<
        String, Role, (binding: PrivateVideoBinding, inspectionID: UUID), Quote, Never
    >
    private let files: Files

    convenience init(root explicitRoot: URL? = nil) throws {
        try self.init(
            root: explicitRoot,
            ledger: .shared,
            measurementProvider: nil,
            unlink: PrivateMediaDirectory.remove
        )
    }

    #if SUWOP_VRT
        convenience init(
            testingRoot: URL,
            ledger: PrivateMediaAllocationLedger = PrivateMediaAllocationLedger(),
            monotonicNow: @escaping @Sendable () -> ContinuousClock.Instant = { .now },
            availableBytes: @escaping @Sendable (PrivateVideoVolume.Measurement) throws -> Int64,
            unlink: @escaping @Sendable (URL) throws -> Void = PrivateMediaDirectory.remove
        ) throws {
            try self.init(
                root: testingRoot,
                ledger: ledger,
                measurementProvider: availableBytes,
                monotonicNow: monotonicNow,
                unlink: unlink
            )
        }
    #endif

    private init(
        root explicitRoot: URL?,
        ledger: PrivateMediaAllocationLedger,
        measurementProvider: (@Sendable (PrivateVideoVolume.Measurement) throws -> Int64)?,
        monotonicNow: @escaping @Sendable () -> ContinuousClock.Instant = { .now },
        unlink: @escaping @Sendable (URL) throws -> Void
    ) throws {
        files = try Files(
            root: explicitRoot,
            namespace: "SuwopPrivateVideoLeases.noindex",
            ledger: ledger,
            measurementProvider: measurementProvider,
            monotonicNow: monotonicNow,
            unlink: unlink
        )
    }

    func inspect(
        binding: PrivateVideoBinding,
        freshnessDeadline: NativeSubmissionGate.AnchoredDeadline,
        inspectionOwnerID: UUID = UUID()
    ) throws -> Quote {
        try files.inspect(
            .init(
                owner: (binding, inspectionOwnerID),
                resources: [AssetKey(provider: binding.provider, scope: binding.scope, assetID: binding.assetID)],
                failure: .keepReceipt,
                fileError: SuwopError("動画の保存先を用意できません。")
            ),
            key: { $0 },
            files: { id, directory in [.original: .init(id: id, url: directory.appendingPathComponent("payload"))] },
            makeQuote: { id, _, measured in
                Quote(
                    binding: binding,
                    leaseID: id,
                    nonce: UUID().uuidString,
                    freshness: freshnessDeadline,
                    volume: measured
                )
            }
        )
    }

    func releaseInspection(binding: PrivateVideoBinding, inspectionOwnerID: UUID) throws {
        try files.release { state in
            let selected = state.filter { $0.value.owner.inspectionID == inspectionOwnerID }
            guard !selected.isEmpty, selected.values.allSatisfy({ $0.owner.binding == binding }) else {
                throw CancellationError()
            }
            return Array(selected.keys)
        }
    }

    func quote(binding: PrivateVideoBinding, facts: ImmichLockedVideoStorageFacts) throws -> Quote {
        try files.records.withLock { state in
            guard let record = state[facts.leaseID], record.owner.binding == binding,
                  record.quote?.nonce == facts.measurementNonce,
                  record.quote?.freshness.unixMilliseconds == facts.deadlineUnixMilliseconds
            else { throw CancellationError() }
            guard let quote = record.quote else { throw CancellationError() }
            return quote
        }
    }

    func otherUnallocated(excluding leaseID: String) throws -> Int64 {
        try files.records.withLock { state in
            let owner = state[leaseID]?.allocation ?? PrivateMediaAllocation.Owner(resources: [])
            let volumeID = try state[leaseID]?.quote?.volume.volumeIdentifier ?? files.volume.measure().volumeIdentifier
            return try files.ledger.otherUnallocated(volumeID: volumeID, excluding: owner)
        }
    }

    func commit(quote: Quote, budget: PrivateVideoAllocation.Budget) throws {
        try files.records.withLock { state in
            guard let record = state[quote.leaseID], record.owner.binding == quote.binding,
                  let stored = record.quote, stored.nonce == quote.nonce,
                  stored.freshness.isCurrent(at: files.monotonicNow()),
                  quote.volume.allocationUnitBytes == budget.unit else { throw CancellationError() }
            try files.admit(
                record,
                contract: .init(
                    totalReceived: budget.maximum,
                    diskCeiling: PrivateVideoAllocation.rounded(budget.maximum, unit: budget.unit),
                    headroom: budget.minimumRemaining,
                    representations: []
                ),
                members: [.init(role: .original, maximum: budget.maximum, mode: budget.mode)]
            )
        }
    }

    #if SUWOP_VRT
        func append(_ bytes: Data, quote: Quote, deadline: NativeSubmissionGate.AnchoredDeadline) throws {
            try appendAuthorized(bytes, quote: quote, deadline: deadline)
        }
    #endif

    func append(_ bytes: Data, quote: Quote, acquisition: PrivateVideoAcquisition) throws {
        // Hold execution authority through the actual file write; renewal never resets the fixed budget/counters.
        try acquisition.authorized { try appendAuthorized(bytes, quote: quote) }
    }

    private func appendAuthorized(
        _ bytes: Data, quote: Quote, deadline: NativeSubmissionGate.AnchoredDeadline? = nil
    ) throws {
        try files.records.withLock { state in
            guard let record = state[quote.leaseID], record.owner.binding == quote.binding,
                  record.quote?.nonce == quote.nonce, deadline.map({ $0.isCurrent(at: files.monotonicNow()) }) ?? true
            else {
                throw CancellationError()
            }
            try files.append(bytes, record: record, role: .original)
        }
    }

    func finish(quote: Quote) throws -> URL {
        try files.records.withLock { state in
            guard let record = state[quote.leaseID], record.owner.binding == quote.binding,
                  record.quote?.nonce == quote.nonce else { throw CancellationError() }
            return try files.finish(record: record, role: .original)
        }
    }

    #if SUWOP_VRT
        struct TestState {
            let url: URL
            let claimed: Int64
            let written: Int64
            let finished: Bool
            let failed: Bool
        }

        func inspectionFilesForTesting(ownerID: UUID) -> [URL] {
            files.records
                .withLock {
                    $0.values.filter { $0.owner.inspectionID == ownerID }.compactMap { $0.files[.original]?.url }
                }
        }

        func stateForTesting(leaseID: String) -> TestState? {
            files.records.withLock { state in
                guard let record = state[leaseID], let url = record.files[.original]?.url,
                      let file = files.ledger.file(owner: record.allocation, fileID: leaseID)
                else {
                    return nil
                }
                return TestState(
                    url: url,
                    claimed: file.claimedThrough,
                    written: file.written,
                    finished: file.finished,
                    failed: file.failed
                )
            }
        }
    #endif

    func release(binding: PrivateVideoBinding, leaseID: String) throws {
        try files.release { state in
            state[leaseID]?.owner.binding == binding ? [leaseID] : []
        }
    }
}

/// Cache successes only: transient namespace contention remains retryable on the next user attempt.
final class PrivateVideoFileFactory: Sendable {
    private let root: URL?
    private let cached = OSAllocatedUnfairLock(initialState: PrivateVideoFiles?.none)

    init(root: URL? = nil) {
        self.root = root
    }

    func get() throws -> PrivateVideoFiles {
        try cached.withLock { value in
            if let value {
                return value
            }
            let created = try PrivateVideoFiles(root: root)
            value = created
            return created
        }
    }
}
