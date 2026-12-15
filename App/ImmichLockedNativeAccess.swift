import Foundation
import SuwopShell

/// Native raster staging retains identity bindings, never the bearer request.
/// Eligibility and URLs come exclusively from the live Rust capability.
@MainActor final class ImmichLockedNativeAccess {
    typealias RasterFetch = @MainActor (StagedImageTicket, HTTPExecutor) async throws -> PlatformImage
    private typealias Binding = StagedRasterBinding<PrivateRasterScope>

    private let raster = StagedRasterAuthority<PrivateRasterScope, Void>()
    private let fetchRaster: RasterFetch?
    private let submissionGate: NativeSubmissionGate
    private var sceneID: String?
    private var phase: ProtectionScenePhase = .background
    private var runtime: RustRuntime?
    private var currentView: (@MainActor () async throws -> ImmichLockedView)?
    var beforeRead: (@MainActor () async throws -> Void)?
    #if SUWOP_VRT
        var stagingCount: Int {
            raster.stagingCount
        }

        var latestRequestID: String? {
            raster.latestRequestID
        }

        var activeRequestID: String? {
            raster.activeRequestID
        }
    #endif

    init(
        submissionGate: NativeSubmissionGate = NativeSubmissionGate(),
        fetchRaster: RasterFetch? = nil
    ) {
        self.submissionGate = submissionGate
        self.fetchRaster = fetchRaster
    }

    func configure(runtime: RustRuntime) {
        self.runtime = runtime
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
        raster.invalidate()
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
        raster.select(id)
    }

    func cancellationHandle() -> Task<Void, Error>? {
        raster.cancellationHandle()
    }

    func read(
        _ ticket: StagedImageTicket, authority: ImmichLockedImageAuthority, http: HTTPExecutor
    ) async throws -> StagedImageResult {
        let binding = Binding(ticket, scope: .init(entryID: authority.entryID, grantID: authority.grantID))
        try raster.requireSelection(ticket.requestID)
        let admission = StagedRasterAuthority<PrivateRasterScope, Void>.Admission.afterJoin {
            try await self.beforeRead?()
        }
        return try await raster.read(binding, context: (), admission: admission) {
            _ = try await self.validate(binding)
        } requireCurrent: { _ in
            try raster.requireSelection(ticket.requestID)
        } fetch: {
            if let fetchRaster = self.fetchRaster {
                return try await StagedRaster(image: fetchRaster(ticket, http))
            }
            return try await StagedRaster(image: Self.fetch(authority.request, http: http))
        }
    }

    func publish(
        _ ticket: StagedImageTicket, authority: ImmichLockedImageAuthority, stagedID: String
    ) async throws -> StagedImageResult {
        let binding = Binding(ticket, scope: .init(entryID: authority.entryID, grantID: authority.grantID))
        return try await raster.publish(binding, stagedID: stagedID) {
            _ = try await validate(binding)
        } result: { stage in
            try raster.requireSelection(ticket.requestID)
            return stage.result(stagedID: stagedID)
        }
    }

    func image(_ access: ImmichLockedImageAccess, sceneID: String) async throws -> PlatformImage {
        guard access.sceneID == sceneID else { throw CancellationError() }
        try raster.requireSelection(access.requestID)
        return try await raster.image(stagedID: access.stagedID) {
            $0.requestID == access.requestID && $0.scope.entryID == access.entryID &&
                $0.scope.grantID == access.grantID && $0.sceneID == access.sceneID && $0.generation == access.generation
        } validate: { stage in
            let view = try await validate(stage.binding)
            guard view.image?.stagedID == access.stagedID, view.image?.requestID == access.requestID else {
                throw CancellationError()
            }
        }
    }

    func visibilitySubmission(
        _ authorization: ImmichVisibilityAuthorization, receivedAt receipt: ShellOperation.Receipt
    ) async throws -> NativeSubmissionPermit {
        guard phase == .active, sceneID == authorization.sceneID, let currentView else { throw CancellationError() }
        let deadline = receipt.deadline(remainingMilliseconds: authorization.remainingMilliseconds)
        let captured = raster.epoch
        let view = try await currentView()
        guard raster.epoch == captured, phase == .active, sceneID == authorization.sceneID,
              view.state == .open, view.sceneID == authorization.sceneID,
              view.grantID == authorization.grantID, view.generation == authorization.generation
        else { throw CancellationError() }
        try submissionGate.requireCurrent(deadline)
        return submissionGate.permit(.monotonicExpiring(deadline))
    }

    func release(stagedID: String) {
        raster.release(stagedID: stagedID)
    }

    func release(generation: Int64) {
        raster.revoke { $0.generation <= generation }
    }

    @discardableResult private func validate(_ binding: Binding) async throws -> ImmichLockedView {
        guard phase == .active, sceneID == binding.sceneID, let currentView else { throw CancellationError() }
        let captured = raster.epoch
        let view = try await currentView()
        let entry = try await runtime?.lockedEntry(view, id: binding.scope.entryID)
        guard raster.epoch == captured, view.state == .open, view.sceneID == binding.sceneID,
              view.grantID == binding.scope.grantID, view.generation == binding.generation,
              entry?.asset.key == binding.key, entry?.asset.revision == binding.revision
        else { throw CancellationError() }
        return view
    }

    private static func fetch(_ request: HttpRequest, http: HTTPExecutor) async throws -> PlatformImage {
        let bytes = try await http.thumbnail(request)
        guard let image = PlatformImage(data: bytes) else { throw SuwopError("写真を表示できません。") }
        return image
    }
}
