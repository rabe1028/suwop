import Foundation
import SuwopShell

/// Mechanical pair-file ownership. The manager maps real Rust DTOs into these non-Codable constraints.
/// This facade does not issue budgets, select resources, or authorize original reads/presentation.
final class PrivateLiveFiles: Sendable {
    enum Role: String, Sendable, CaseIterable { case parent, motion }

    struct Binding: Sendable, Equatable {
        let requestID: String
        let planID: String
        let sceneID: String
        let grantID: String
        let generation: Int64
        let parentKey: AssetKey
        let motionKey: AssetKey
    }

    typealias MemberLimit = PrivateMediaFileLimit<Role>

    struct Contract: Sendable, Equatable {
        let totalReceived: Int64
        let diskCeiling: Int64
        let headroom: Int64
        let members: [MemberLimit]
        let representations: [PrivateMediaAllocation.Reservation]
    }

    struct Quote: Sendable {
        let binding: Binding
        let owner: PrivateLiveOwner
        let leaseID: String
        let nonce: String
        let freshness: NativeSubmissionGate.AnchoredDeadline
        let anchor: ContinuousClock.Instant
        let volume: PrivateVideoVolume.Measurement
    }

    private struct Admission: Sendable {
        let contract: Contract
        let acquisition: PrivateMediaAcquisition
    }

    private typealias Files = PrivateMediaFiles<
        UUID,
        Role,
        (binding: Binding, identity: PrivateLiveOwner),
        Quote,
        Admission
    >
    private let files: Files

    convenience init(root: URL? = nil) throws {
        try self.init(root: root, ledger: .shared, measurementProvider: nil, unlink: PrivateMediaDirectory.remove)
    }

    #if SUWOP_VRT
        convenience init(
            testingRoot: URL,
            ledger: PrivateMediaAllocationLedger,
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
        root: URL?,
        ledger: PrivateMediaAllocationLedger,
        measurementProvider: (@Sendable (PrivateVideoVolume.Measurement) throws -> Int64)?,
        monotonicNow: @escaping @Sendable () -> ContinuousClock.Instant = { .now },
        unlink: @escaping @Sendable (URL) throws -> Void
    ) throws {
        files = try Files(
            root: root,
            namespace: "SuwopPrivateLiveLeases.noindex",
            ledger: ledger,
            measurementProvider: measurementProvider,
            monotonicNow: monotonicNow,
            unlink: unlink
        )
    }

    func inspect(
        binding: Binding, owner: PrivateLiveOwner, deadline: NativeSubmissionGate.AnchoredDeadline
    ) throws -> Quote {
        guard binding.parentKey != binding.motionKey, deadline.isCurrent(at: files.monotonicNow())
        else { throw CancellationError() }
        return try files.inspect(
            .init(
                owner: (binding, owner),
                resources: [binding.parentKey, binding.motionKey],
                failure: .removeOwner,
                fileError: CancellationError()
            ),
            key: { _ in owner.id },
            files: { _, directory in
                Dictionary(uniqueKeysWithValues: Role.allCases.map {
                    ($0, .init(id: $0.rawValue, url: directory.appendingPathComponent($0.rawValue)))
                })
            },
            makeQuote: { id, anchor, measured in
                guard deadline.isCurrent(at: files.monotonicNow()) else { throw CancellationError() }
                return Quote(
                    binding: binding,
                    owner: owner,
                    leaseID: id,
                    nonce: UUID().uuidString,
                    freshness: deadline,
                    anchor: anchor,
                    volume: measured
                )
            }
        )
    }

    func otherUnallocated(quote: Quote) throws -> Int64 {
        try files.records.withLock { state in
            let record = try exact(quote, state: state)
            return try files.ledger.otherUnallocated(
                volumeID: quote.volume.volumeIdentifier,
                excluding: record.allocation
            )
        }
    }

    /// Both role commitments are admitted together under the SAME acquisition controller.
    /// Repeated identical admission is inert; renewal cannot replace a contract or reset counters.
    func commit(quote: Quote, contract: Contract, acquisition: PrivateMediaAcquisition) throws {
        try acquisition.authorized {
            try files.records.withLock { state in
                var record = try exact(quote, state: state)
                if let installed = record.admission?.contract {
                    guard installed == contract,
                          record.admission?.acquisition === acquisition else { throw CancellationError() }
                    return
                }
                guard quote.freshness.isCurrent(at: files.monotonicNow()) else { throw CancellationError() }
                try files.admit(
                    record,
                    contract: .init(
                        totalReceived: contract.totalReceived,
                        diskCeiling: contract.diskCeiling,
                        headroom: contract.headroom,
                        representations: contract.representations
                    ),
                    members: contract.members
                )
                record.admission = Admission(contract: contract, acquisition: acquisition)
                state[quote.owner.id] = record
            }
        }
    }

    func sink(quote: Quote, role: Role) throws -> PrivateMediaDownloadSink {
        try files.records.withLock { state in
            let record = try exact(quote, state: state)
            guard record.admission?.contract != nil else { throw CancellationError() }
        }
        return PrivateMediaDownloadSink(
            append: { [self] bytes, acquisition in
                try acquisition.authorized {
                    try files.records.withLock { state in
                        let record = try exact(quote, state: state)
                        guard record.admission?.acquisition === acquisition else { throw CancellationError() }
                        try files.append(bytes, record: record, role: role)
                    }
                }
            },
            finish: { [self] acquisition in
                try files.records.withLock { state in
                    let record = try exact(quote, state: state)
                    guard record.admission?.acquisition === acquisition else { throw CancellationError() }
                    return try files.finish(record: record, role: role)
                }
            }
        )
    }

    /// Only completed originals may be named for PhotoKit, before any request/object/surface is created.
    /// No extra file/copy/representation is created. Lock order remains acquisition -> facade -> ledger.
    func presentationFiles(quote: Quote, acquisition: PrivateMediaAcquisition) throws -> [Role: URL] {
        let suffixes = try acquisition.authorized {
            try files.records.withLock { state in
                let record = try exact(quote, state: state)
                guard record.admission?.acquisition === acquisition else { throw CancellationError() }
                return try Dictionary(uniqueKeysWithValues: Role.allCases.map { role in
                    guard let file = record.files[role] else { throw CancellationError() }
                    let url = try files.ledger.finishedFile(owner: record.allocation, fileID: file.id)
                    return try (role, PrivateLiveResourceFormat.suffix(url: url, role: role))
                })
            }
        }
        // Metadata may consume time. Recheck the actual monotonic controller before EACH naming transaction.
        var result: [Role: URL] = [:]
        for role in Role.allCases {
            result[role] = try acquisition.authorized {
                try files.records.withLock { state in
                    var record = try exact(quote, state: state)
                    guard record.admission?.acquisition === acquisition, let file = record.files[role],
                          let suffix = suffixes[role] else { throw CancellationError() }
                    let url = try files.ledger.renameFinished(owner: record.allocation, fileID: file.id, suffix: suffix)
                    record.files[role] = .init(id: file.id, url: url)
                    state[quote.owner.id] = record // Keep each rename reachable if its sibling later fails/expires.
                    return url
                }
            }
        }
        return result
    }

    /// The lifecycle manager must JOIN all captured consumers first. Nil ID also addresses prequote cleanup.
    func release(binding: Binding, owner: PrivateLiveOwner, leaseID: String?) throws {
        try files.release { state in
            guard let record = state[owner.id] else { return [] }
            guard record.owner.identity == owner, record.owner.binding == binding,
                  leaseID.map({ $0 == record.leaseID }) ?? true else { throw CancellationError() }
            return [owner.id]
        }
    }

    #if SUWOP_VRT
        func retainedForTesting(owner: PrivateLiveOwner) -> Bool {
            files.records.withLock { $0[owner.id]?.owner.identity == owner }
        }

        func stateForTesting(quote: Quote, role: Role) throws -> PrivateMediaAllocation.FileState? {
            try files.records.withLock { state in
                let record = try exact(quote, state: state)
                guard let file = record.files[role] else { throw CancellationError() }
                return files.ledger.file(owner: record.allocation, fileID: file.id)
            }
        }
    #endif

    private func exact(_ quote: Quote, state: [UUID: Files.Record]) throws -> Files.Record {
        guard let record = state[quote.owner.id], record.owner.identity == quote.owner,
              record.owner.binding == quote.binding,
              record.registered, let stored = record.quote, stored.leaseID == quote.leaseID,
              stored.nonce == quote.nonce, stored.freshness == quote.freshness,
              stored.anchor == quote.anchor, stored.volume == quote.volume else { throw CancellationError() }
        return record
    }
}
