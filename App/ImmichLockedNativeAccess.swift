import Foundation
import SuwopShell

/// Native raster staging retains identity bindings, never the bearer request.
/// Eligibility and URLs come exclusively from the live Rust capability.
@MainActor final class ImmichLockedNativeAccess {
    typealias RasterFetch = @MainActor (ImmichLockedImageTicket, HTTPExecutor) async throws -> PlatformImage

    @MainActor private final class RasterRead {
        var image: PlatformImage?
    }

    private struct Binding {
        let requestID: String
        let entryID: String
        let grantID: String
        let sceneID: String
        let generation: Int64
        let key: AssetKey
        let revision: String

        init(_ ticket: ImmichLockedImageTicket) {
            requestID = ticket.requestID
            entryID = ticket.entryID
            grantID = ticket.grantID
            sceneID = ticket.sceneID
            generation = ticket.generation
            key = ticket.key
            revision = ticket.expectedRevision
        }
    }

    private struct Staged {
        let binding: Binding
        let image: PlatformImage
        let epoch: UUID
    }

    private var staged: [String: Staged] = [:]
    private var epoch = UUID()
    private let fetchRaster: RasterFetch
    private let submissionGate: NativeSubmissionGate
    private var sceneID: String?
    private var phase: ProtectionScenePhase = .background
    private var currentView: (@MainActor () async throws -> ImmichLockedView)?
    private var readTask: Task<Void, Error>?
    var beforeRead: (@MainActor () async throws -> Void)?
    private var activeReadID: String?
    private var readingGeneration: Int64?
    private var latestReadID: String?
    #if SUWOP_VRT
        var stagingCount: Int {
            staged.count
        }

        var latestRequestID: String? {
            latestReadID
        }

        var activeRequestID: String? {
            activeReadID
        }
    #endif

    init(
        submissionGate: NativeSubmissionGate = NativeSubmissionGate(),
        fetchRaster: @escaping RasterFetch = ImmichLockedNativeAccess.fetch
    ) {
        self.submissionGate = submissionGate
        self.fetchRaster = fetchRaster
    }

    func configure(runtime: RustRuntime) {
        configure(view: { try await runtime.snapshot().view.immichLockedView })
    }

    func configure(view: @escaping @MainActor () async throws -> ImmichLockedView) {
        currentView = view
    }

    func activate(sceneID: String) {
        invalidate()
        self.sceneID = sceneID
        phase = .active
    }

    func deactivate() {
        sceneID = nil
        phase = .background
        invalidate()
    }

    func sceneChanged(sceneID: String, phase: ProtectionScenePhase) {
        guard self.sceneID == sceneID else { return }
        self.phase = phase
        if phase != .active {
            invalidate()
        }
    }

    func invalidate() {
        submissionGate.invalidate()
        epoch = UUID()
        readTask?.cancel()
        latestReadID = nil
        staged.removeAll()
    }

    func prepareSelection(
        _ event: [String: JSONValue],
        imageID: String?,
        videoID: String?,
        liveID: String?
    ) -> Bool {
        // Cancelling a still-current Rust raster is treated as a grant failure.
        let id = event["requestID"]?.string
        switch event["type"]?.string {
        case "requestImmichLockedImage":
            guard let id, id == imageID else { return false }
            expectImageRequest(id)
        case "requestImmichLockedVideo":
            guard let id, id == videoID else { return false }
            invalidate()
        case "requestImmichLockedLive":
            guard let id, id == liveID else { return false }
            invalidate()
        default: break
        }
        return true
    }

    func expectImageRequest(_ id: String) {
        latestReadID = id
        readTask?.cancel()
    }

    func cancellationHandle() -> Task<Void, Error>? {
        readTask?.cancel()
        return readTask
    }

    func read(_ ticket: ImmichLockedImageTicket, http: HTTPExecutor) async throws -> ImmichLockedImageResult {
        let binding = Binding(ticket)
        let captured = epoch
        guard latestReadID == ticket.requestID else { throw CancellationError() }
        if let previous = readTask {
            previous.cancel()
            _ = try? await previous.value
        }
        try await beforeRead?()
        try await validate(binding)
        guard epoch == captured, latestReadID == ticket.requestID else { throw CancellationError() }
        let raster = RasterRead()
        let task = Task {
            try Task.checkCancellation()
            raster.image = try await fetchRaster(ticket, http)
            try Task.checkCancellation()
        }
        readTask = task
        activeReadID = ticket.requestID
        readingGeneration = ticket.generation
        defer {
            if activeReadID == ticket.requestID {
                readTask = nil
                activeReadID = nil
                readingGeneration = nil
            }
        }
        try await withTaskCancellationHandler {
            try await task.value
        } onCancel: { task.cancel() }
        try await validate(binding)
        guard epoch == captured, latestReadID == ticket.requestID, let image = raster.image else {
            throw CancellationError()
        }
        let id = UUID().uuidString
        staged[id] = Staged(binding: binding, image: image, epoch: captured)
        return ImmichLockedImageResult(requestID: ticket.requestID, stagedID: id)
    }

    func publish(_ ticket: ImmichLockedImageTicket, stagedID: String) async throws -> ImmichLockedImageResult {
        let binding = Binding(ticket)
        try await validate(binding)
        guard let item = staged[stagedID], item.epoch == epoch,
              item.binding.requestID == binding.requestID, item.binding.entryID == binding.entryID,
              item.binding.grantID == binding.grantID, item.binding.sceneID == binding.sceneID,
              item.binding.generation == binding.generation, item.binding.key == binding.key,
              item.binding.revision == binding.revision, latestReadID == ticket.requestID
        else { throw CancellationError() }
        return ImmichLockedImageResult(requestID: ticket.requestID, stagedID: stagedID)
    }

    func image(_ access: ImmichLockedImageAccess, sceneID: String) async throws -> PlatformImage {
        guard access.sceneID == sceneID, let item = staged[access.stagedID], item.epoch == epoch,
              item.binding.requestID == access.requestID, item.binding.entryID == access.entryID,
              item.binding.grantID == access.grantID, item.binding.sceneID == access.sceneID,
              item.binding.generation == access.generation, latestReadID == access.requestID
        else { throw CancellationError() }
        let captured = epoch
        let view = try await validate(item.binding)
        guard epoch == captured, view.image?.stagedID == access.stagedID,
              view.image?.requestID == access.requestID, staged[access.stagedID] != nil
        else { throw CancellationError() }
        return item.image
    }

    func visibilitySubmission(
        _ authorization: ImmichVisibilityAuthorization, receivedAt receipt: ShellOperation.Receipt
    ) async throws -> NativeSubmissionPermit {
        guard phase == .active, sceneID == authorization.sceneID, let currentView else { throw CancellationError() }
        let deadline = NativeSubmissionGate.AnchoredDeadline(
            unixMilliseconds: authorization.deadlineUnixMilliseconds,
            receivedAt: receipt
        )
        let captured = epoch
        let view = try await currentView()
        guard epoch == captured, phase == .active, sceneID == authorization.sceneID,
              view.state == .open, view.sceneID == authorization.sceneID,
              view.grantID == authorization.grantID, view.generation == authorization.generation
        else { throw CancellationError() }
        try submissionGate.requireCurrent(deadline)
        return submissionGate.permit(.lockedExpiring(deadline))
    }

    func release(stagedID: String) {
        staged.removeValue(forKey: stagedID)
    }

    func release(generation: Int64) {
        // The supplied generation is revoked inclusively; newer grants remain valid.
        staged = staged.filter { $0.value.binding.generation > generation }
        if let readingGeneration, readingGeneration <= generation {
            readTask?.cancel()
        }
    }

    @discardableResult private func validate(_ binding: Binding) async throws -> ImmichLockedView {
        guard phase == .active, sceneID == binding.sceneID, let currentView else { throw CancellationError() }
        let captured = epoch
        let view = try await currentView()
        guard epoch == captured, view.state == .open, view.sceneID == binding.sceneID,
              view.grantID == binding.grantID, view.generation == binding.generation,
              view.entries?.contains(where: {
                  $0.id == binding.entryID && $0.asset.key == binding.key && $0.asset.revision == binding.revision
              }) == true
        else { throw CancellationError() }
        return view
    }

    private static func fetch(_ ticket: ImmichLockedImageTicket, http: HTTPExecutor) async throws -> PlatformImage {
        let bytes = try await http.thumbnail(ticket.request)
        guard let image = PlatformImage(data: bytes) else { throw SuwopError("写真を表示できません。") }
        return image
    }
}
