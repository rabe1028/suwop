import Foundation
import SuwopShell

struct StagedRasterBinding<Scope: Equatable>: Equatable {
    let requestID: String
    let sceneID: String
    let key: AssetKey
    let generation: Int64
    let revision: String
    let scope: Scope

    init(_ ticket: StagedImageTicket, scope: Scope) {
        requestID = ticket.requestID
        sceneID = ticket.sceneID
        key = ticket.key
        generation = ticket.generation
        revision = ticket.expectedRevision
        self.scope = scope
    }
}

struct PrivateRasterScope: Equatable, Sendable {
    let entryID: String
    let grantID: String
}

enum StagedRasterSlot: Hashable {
    case selection
    case ordinary(scene: String, key: AssetKey, kind: OrdinarySelectedImageKind)
}

struct StagedRaster {
    enum Access {
        case standard
        case protected(StoredAsset?)
    }

    let image: PlatformImage
    var access: Access = .standard
}

@MainActor final class StagedRasterAuthority<Scope: Equatable & Sendable, Context: Sendable> {
    typealias Binding = StagedRasterBinding<Scope>

    enum Admission {
        case standard
        case validateBeforeJoin
        case afterJoin(@MainActor () async throws -> Void)
        case checkBeforeValidation

        var checksBeforeValidation: Bool {
            if case .checkBeforeValidation = self {
                return true
            }
            return false
        }
    }

    struct Stage {
        let binding: Binding
        let raster: StagedRaster
        let epoch: UUID
        let context: Context

        func result(stagedID: String) -> StagedImageResult {
            switch raster.access {
            case .standard:
                StagedImageResult(requestID: binding.requestID, stagedID: stagedID)
            case let .protected(fresh):
                StagedImageResult(
                    freshAppleAsset: fresh,
                    fullAccess: true,
                    requestID: binding.requestID,
                    stagedID: stagedID
                )
            }
        }
    }

    @MainActor private final class ReadOutput {
        var raster: StagedRaster?
    }

    private struct ReadJob {
        let binding: Binding
        let task: Task<Void, Error>
    }

    private var stages: [String: Stage] = [:]
    private var reads: [StagedRasterSlot: ReadJob] = [:]
    private(set) var epoch = UUID()
    private(set) var latestRequestID: String?

    private let capacity: Int?
    private var activeReads = 0
    private var waiters: [UUID: CheckedContinuation<Void, Never>] = [:]

    init(capacity: Int? = nil) {
        self.capacity = capacity
    }

    #if SUWOP_VRT
        var stagingCount: Int {
            stages.count
        }

        var activeRequestID: String? {
            activeSelection?.requestID
        }
    #endif

    var activeSelection: Binding? {
        reads[.selection]?.binding
    }

    func select(_ id: String?, cancelPrevious: Bool = true) {
        latestRequestID = id
        if cancelPrevious {
            reads[.selection]?.task.cancel()
        }
    }

    func cancellationHandle() -> Task<Void, Error>? {
        let task = reads[.selection]?.task
        task?.cancel()
        return task
    }

    func requireSelection(_ requestID: String) throws {
        guard latestRequestID == requestID else { throw CancellationError() }
    }

    func read(
        _ binding: Binding,
        in slot: StagedRasterSlot = .selection,
        context: Context,
        admission: Admission = .standard,
        validate: @escaping @MainActor () async throws -> Void,
        requireCurrent: @MainActor (UUID) throws -> Void,
        fetch: @escaping @MainActor () async throws -> StagedRaster
    ) async throws -> StagedImageResult {
        let captured = epoch
        func requireRead() throws {
            guard epoch == captured else { throw CancellationError() }
            try requireCurrent(captured)
        }
        if case .validateBeforeJoin = admission {
            try await validate()
        }
        if let previous = reads[slot]?.task {
            previous.cancel()
            _ = await previous.result
        }
        if case let .afterJoin(prepare) = admission {
            try await prepare()
        }
        if admission.checksBeforeValidation {
            try requireRead()
        }
        try await validate()
        try requireRead()

        let output = ReadOutput()
        let task = Task {
            try Task.checkCancellation()
            output.raster = try await load(validate: validate, fetch: fetch)
            try Task.checkCancellation()
        }
        reads[slot] = ReadJob(binding: binding, task: task)
        defer {
            if reads[slot]?.task == task {
                reads.removeValue(forKey: slot)
            }
        }
        try await withTaskCancellationHandler { try await task.value } onCancel: { task.cancel() }
        if admission.checksBeforeValidation {
            try requireRead()
        }
        try await validate()
        try requireRead()
        guard let raster = output.raster else { throw CancellationError() }
        let id = UUID().uuidString
        let stage = Stage(binding: binding, raster: raster, epoch: captured, context: context)
        stages[id] = stage
        return stage.result(stagedID: id)
    }

    func publish(
        _ binding: Binding,
        stagedID: String,
        validate: @MainActor () async throws -> Void,
        result: @MainActor (Stage) throws -> StagedImageResult
    ) async throws -> StagedImageResult {
        try await validate()
        let stage = try retained(stagedID) { $0 == binding }
        return try result(stage)
    }

    func image(
        stagedID: String,
        requireRetained: Bool = true,
        matches: (Binding) -> Bool,
        validate: @MainActor (Stage) async throws -> Void
    ) async throws -> PlatformImage {
        let stage = try retained(stagedID, matches: matches)
        try await validate(stage)
        guard epoch == stage.epoch, !requireRetained || stages[stagedID] != nil else {
            throw CancellationError()
        }
        return stage.raster.image
    }

    func retained(_ id: String, matches: (Binding) -> Bool) throws -> Stage {
        guard let stage = stages[id], stage.epoch == epoch, matches(stage.binding) else { throw CancellationError() }
        return stage
    }

    func release(stagedID: String) {
        stages.removeValue(forKey: stagedID)
    }

    func release(where revoked: (Binding) -> Bool) {
        stages = stages.filter { !revoked($0.value.binding) }
    }

    func revoke(where revoked: (Binding) -> Bool) {
        for job in reads.values where revoked(job.binding) {
            job.task.cancel()
        }
        release(where: revoked)
        wakeWaiters()
    }

    func invalidate() {
        epoch = UUID()
        latestRequestID = nil
        revoke { _ in true }
    }

    private func load(
        validate: @MainActor () async throws -> Void,
        fetch: @MainActor () async throws -> StagedRaster
    ) async throws -> StagedRaster {
        guard let capacity else { return try await fetch() }
        try await acquireCapacity(capacity)
        defer {
            activeReads -= 1
            wakeWaiters()
        }
        try await validate()
        return try await fetch()
    }

    private func acquireCapacity(_ capacity: Int) async throws {
        while activeReads >= capacity {
            let id = UUID()
            await withTaskCancellationHandler {
                await withCheckedContinuation { waiters[id] = $0 }
            } onCancel: {
                Task { @MainActor [weak self] in self?.waiters.removeValue(forKey: id)?.resume() }
            }
            try Task.checkCancellation()
        }
        try Task.checkCancellation()
        activeReads += 1
    }

    private func wakeWaiters() {
        let pending = waiters.values
        waiters.removeAll()
        for waiter in pending {
            waiter.resume()
        }
    }
}
