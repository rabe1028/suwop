import Foundation
import os
import SuwopShell

final class PrivateMediaFiles<
    Key: Hashable & Sendable,
    Role: Hashable & Sendable,
    Owner: Sendable,
    Quote: Sendable,
    Admission: Sendable
>: Sendable {
    struct Record: Sendable {
        let owner: Owner
        let leaseID: String
        let directory: URL
        var files: [Role: PrivateMediaAllocation.File]
        let allocation: PrivateMediaAllocation.Owner
        var quote: Quote?
        var admission: Admission?
        fileprivate(set) var registered = false
    }

    enum InspectionFailure: Sendable {
        case keepReceipt
        case removeOwner
    }

    struct Inspection: Sendable {
        let owner: Owner
        let resources: [AssetKey]
        let failure: InspectionFailure
        let fileError: any Error
    }

    let records = OSAllocatedUnfairLock(initialState: [Key: Record]())
    let ledger: PrivateMediaAllocationLedger
    let volume: PrivateVideoVolume
    let monotonicNow: @Sendable () -> ContinuousClock.Instant
    private let namespace: PrivateVideoNamespace
    private let measurementProvider: (@Sendable (PrivateVideoVolume.Measurement) throws -> Int64)?
    private let unlink: @Sendable (URL) throws -> Void

    init(
        root: URL?,
        namespace name: String,
        ledger: PrivateMediaAllocationLedger,
        measurementProvider: (@Sendable (PrivateVideoVolume.Measurement) throws -> Int64)?,
        monotonicNow: @escaping @Sendable () -> ContinuousClock.Instant,
        unlink: @escaping @Sendable (URL) throws -> Void
    ) throws {
        self.ledger = ledger
        self.measurementProvider = measurementProvider
        self.monotonicNow = monotonicNow
        self.unlink = unlink
        let directory = try root ?? FileManager.default.url(
            for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true
        ).appendingPathComponent(name, isDirectory: true)
        namespace = try PrivateVideoNamespace(root: directory)
        volume = PrivateVideoVolume(directory: namespace.directory)
    }

    func inspect(
        _ inspection: Inspection,
        key: @Sendable (String) -> Key,
        files: @Sendable (String, URL) -> [Role: PrivateMediaAllocation.File],
        makeQuote: @Sendable (String, ContinuousClock.Instant, PrivateVideoVolume.Measurement) throws -> Quote
    ) throws -> Quote {
        try records.withLock { state in
            let leaseID = UUID().uuidString
            let id = key(leaseID)
            guard state[id] == nil else { throw CancellationError() }
            let directory = namespace.directory.appendingPathComponent(leaseID, isDirectory: true)
            var record = Record(
                owner: inspection.owner,
                leaseID: leaseID,
                directory: directory,
                files: files(leaseID, directory),
                allocation: .init(resources: inspection.resources)
            )
            state[id] = record
            let anchor = ContinuousClock.now
            do {
                try createFiles(record, fileError: inspection.fileError)
                let measured = try ledger.register(
                    owner: record.allocation, files: Array(record.files.values), measure: measure
                )
                record.registered = true
                state[id] = record
                let quote = try makeQuote(leaseID, anchor, measured)
                state[id]?.quote = quote
                return quote
            } catch {
                try remove(record)
                switch inspection.failure {
                case .keepReceipt:
                    record.registered = false
                    state[id] = record
                case .removeOwner:
                    state.removeValue(forKey: id)
                }
                throw error
            }
        }
    }

    func admit(
        _ record: Record,
        contract: PrivateMediaAllocation.Contract,
        members: [PrivateMediaFileLimit<Role>]
    ) throws {
        guard members.count == record.files.count, Set(members.map(\.role)) == Set(record.files.keys)
        else { throw CancellationError() }
        let limits = try members.map { member in
            guard let file = record.files[member.role] else { throw CancellationError() }
            return PrivateMediaAllocation.Limit(fileID: file.id, maximum: member.maximum, mode: member.mode)
        }
        try ledger.admit(owner: record.allocation, contract: contract, limits: limits, measure: measure)
    }

    func append(_ bytes: Data, record: Record, role: Role) throws {
        guard let file = record.files[role] else { throw CancellationError() }
        try ledger.append(owner: record.allocation, fileID: file.id, bytes: bytes, measure: measure)
    }

    func finish(record: Record, role: Role) throws -> URL {
        guard let file = record.files[role] else { throw CancellationError() }
        return try ledger.finish(owner: record.allocation, fileID: file.id)
    }

    func release(select: @Sendable ([Key: Record]) throws -> [Key]) throws {
        try records.withLock { state in
            for id in try select(state) {
                guard let record = state[id] else { continue }
                try remove(record)
                state.removeValue(forKey: id)
            }
        }
    }

    private func createFiles(_ record: Record, fileError: any Error) throws {
        try FileManager.default.createDirectory(
            at: record.directory, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700]
        )
        var attributes: [FileAttributeKey: Any] = [.posixPermissions: 0o600]
        #if os(iOS)
            attributes[.protectionKey] = FileProtectionType.complete
        #endif
        for file in record.files.values {
            guard FileManager.default.createFile(atPath: file.url.path, contents: nil, attributes: attributes)
            else { throw fileError }
        }
    }

    private func remove(_ record: Record) throws {
        let directory = record.directory
        if record.registered {
            try ledger.release(owner: record.allocation) { [unlink] in try unlink(directory) }
        } else {
            try unlink(directory)
        }
    }

    private func measure() throws -> PrivateVideoVolume.Measurement {
        let actual = try volume.measure()
        guard let measurementProvider else { return actual }
        let available = try measurementProvider(actual)
        return PrivateVideoVolume.Measurement(
            availableBytes: available,
            allocationUnitBytes: actual.allocationUnitBytes,
            capacityClass: actual.capacityClass,
            volumeIdentifier: actual.volumeIdentifier
        )
    }
}

struct PrivateMediaFileLimit<Role: Sendable & Equatable>: Sendable, Equatable {
    let role: Role
    let maximum: Int64
    let mode: ImmichLockedVideoCommitmentMode
}

enum PrivateMediaDirectory {
    static func remove(_ directory: URL) throws {
        if FileManager.default.fileExists(atPath: directory.path) {
            try FileManager.default.removeItem(at: directory)
        }
    }
}
