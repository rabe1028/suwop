import Foundation
import SuwopShell

/// A separate still-raster authority domain. Stages retain no HTTP request or credential.
@MainActor final class OrdinarySelectedNativeAccess {
    private struct Scope: Equatable, Sendable {
        let kind: OrdinarySelectedImageKind
        let proofID: String
    }

    private struct Presentation: Sendable {
        let sceneEpoch: UUID
        let context: ContentPresentationContext
    }

    private typealias Binding = StagedRasterBinding<Scope>

    private var runtime: RustRuntime?
    private let raster = StagedRasterAuthority<Scope, Presentation>(capacity: 4)
    private var expected: [StagedRasterSlot: (id: String, generation: Int64)] = [:]
    private var sceneEpochs: [String: UUID] = [:]
    private var activeScenes: Set<String> = []
    #if SUWOP_VRT
        var imageEffect: (@MainActor (StagedImageTicket) async throws -> PlatformImage)?
        var stagingCount: Int {
            raster.stagingCount
        }
    #endif

    func configure(runtime: RustRuntime) {
        self.runtime = runtime
    }

    func sceneChanged(_ sceneID: String, active: Bool) {
        if active {
            activeScenes.insert(sceneID)
            if sceneEpochs[sceneID] == nil {
                sceneEpochs[sceneID] = UUID()
            }
        } else {
            activeScenes.remove(sceneID)
            close(sceneID: sceneID)
        }
    }

    func expect(key: AssetKey, sceneID: String, kind: OrdinarySelectedImageKind, requestID: String, generation: Int64) {
        let slot = StagedRasterSlot.ordinary(scene: sceneID, key: key, kind: kind)
        if kind == .preview {
            for (old, value) in expected {
                if case .ordinary(sceneID, _, .preview) = old {
                    cancel(sceneID: sceneID, requestID: value.id)
                }
            }
        }
        if let previous = expected[slot] {
            cancel(sceneID: sceneID, requestID: previous.id)
        }
        expected[slot] = (requestID, generation)
    }

    func close(sceneID: String) {
        activeScenes.remove(sceneID)
        sceneEpochs.removeValue(forKey: sceneID)
        expected = expected.filter { !belongs($0.key, to: sceneID) }
        raster.revoke { $0.sceneID == sceneID }
    }

    func invalidate() {
        expected.removeAll()
        raster.invalidate()
    }

    func cancel(sceneID: String, requestID: String) {
        expected = expected.filter { !belongs($0.key, to: sceneID) || $0.value.id != requestID }
        raster.revoke { $0.sceneID == sceneID && $0.requestID == requestID }
    }

    func read(
        _ ticket: StagedImageTicket,
        authority: OrdinarySelectedImageAuthority,
        http: HTTPExecutor,
        context: ContentPresentationContext
    ) async throws -> StagedImageResult {
        let binding = Binding(ticket, scope: Scope(kind: authority.kind, proofID: authority.proofID))
        guard let sceneEpoch = sceneEpochs[ticket.sceneID] else { throw CancellationError() }
        let presentation = Presentation(sceneEpoch: sceneEpoch, context: context)
        let slot = slot(for: binding)
        return try await raster.read(binding, in: slot, context: presentation, admission: .validateBeforeJoin) {
            try await self.validate(binding, context: context, approved: nil)
        } requireCurrent: { epoch in
            try requireLocal(binding, epoch: epoch, sceneEpoch: sceneEpoch, context: context)
        } fetch: {
            try await StagedRaster(image: self.fetch(ticket, request: authority.request, http: http))
        }
    }

    private func fetch(
        _ ticket: StagedImageTicket, request: HttpRequest, http: HTTPExecutor
    ) async throws -> PlatformImage {
        #if SUWOP_VRT
            if let imageEffect {
                return try await imageEffect(ticket)
            }
        #endif
        let bytes = try await http.thumbnail(request)
        guard let image = PlatformImage(data: bytes) else { throw SuwopError("写真を表示できませんでした。") }
        return image
    }

    func publish(
        _ ticket: StagedImageTicket,
        authority: OrdinarySelectedImageAuthority,
        stagedID: String,
        context: ContentPresentationContext
    ) async throws -> StagedImageResult {
        let binding = Binding(ticket, scope: Scope(kind: authority.kind, proofID: authority.proofID))
        return try await raster.publish(binding, stagedID: stagedID) {
            try await validate(binding, context: context, approved: nil)
        } result: { stage in
            try requireLocal(
                binding, epoch: stage.epoch, sceneEpoch: stage.context.sceneEpoch, context: stage.context.context
            )
            return stage.result(stagedID: stagedID)
        }
    }

    func image(_ access: OrdinarySelectedImageAccess) async throws -> PlatformImage {
        try await raster.image(stagedID: access.stagedID) {
            matches($0, access)
        } validate: { stage in
            let context = stage.context.context
            try await validate(stage.binding, context: context, approved: access)
            try requireLocal(stage.binding, epoch: stage.epoch, sceneEpoch: stage.context.sceneEpoch, context: context)
        }
    }

    func contains(_ access: OrdinarySelectedImageAccess) -> Bool {
        do {
            let stage = try raster.retained(access.stagedID) { matches($0, access) }
            try requireLocal(
                stage.binding, epoch: stage.epoch, sceneEpoch: stage.context.sceneEpoch, context: stage.context.context
            )
            return true
        } catch { return false }
    }

    func release(stagedID: String) {
        raster.release(stagedID: stagedID)
    }

    func release(generation: Int64) {
        expected = expected.filter { $0.value.generation > generation }
        raster.revoke { $0.generation <= generation }
    }

    private func validate(
        _ binding: Binding, context: ContentPresentationContext, approved: OrdinarySelectedImageAccess?
    ) async throws {
        guard let runtime else { throw CancellationError() }
        let captured = raster.epoch
        let sceneEpoch = sceneEpochs[binding.sceneID]
        try requireLocal(binding, epoch: captured, sceneEpoch: sceneEpoch, context: context)
        let view = try await runtime.snapshot().view
        try requireLocal(binding, epoch: captured, sceneEpoch: sceneEpoch, context: context)
        guard view.ordinarySelectedGeneration == binding.generation,
              view.ordinarySelectedPresentation.contains(where: {
                  $0.key == binding.key && $0.proofID == binding.scope.proofID && $0.generation == binding.generation
              }) else { throw CancellationError() }
        if let approved {
            guard view.ordinarySelectedImages.contains(where: {
                $0.stagedID == approved.stagedID && matches(binding, $0)
            }) else { throw CancellationError() }
        } else {
            guard view.ordinarySelectedPending.contains(where: {
                $0.requestID == binding.requestID && $0.sceneID == binding.sceneID && $0.key == binding.key &&
                    $0.kind == binding.scope.kind && $0.proofID == binding.scope.proofID && $0.generation == binding
                    .generation
            }) else { throw CancellationError() }
        }
    }

    private func requireLocal(
        _ binding: Binding, epoch captured: UUID, sceneEpoch: UUID?, context: ContentPresentationContext
    ) throws {
        try Task.checkCancellation()
        try context.requireCurrent(sourceKeys: [binding.key])
        let slot = slot(for: binding)
        guard raster.epoch == captured, activeScenes.contains(binding.sceneID), let sceneEpoch,
              expected[slot]?.id == binding.requestID, expected[slot]?.generation == binding.generation,
              sceneEpochs[binding.sceneID] == sceneEpoch else { throw CancellationError() }
    }

    private func slot(for binding: Binding) -> StagedRasterSlot {
        .ordinary(scene: binding.sceneID, key: binding.key, kind: binding.scope.kind)
    }

    private func belongs(_ slot: StagedRasterSlot, to sceneID: String) -> Bool {
        if case .ordinary(sceneID, _, _) = slot {
            return true
        }
        return false
    }

    private func matches(_ lhs: Binding, _ rhs: OrdinarySelectedImageAccess) -> Bool {
        lhs.requestID == rhs.requestID && lhs.sceneID == rhs.sceneID && lhs.key == rhs.key &&
            lhs.scope.kind == rhs.kind && lhs.scope.proofID == rhs.proofID && lhs.generation == rhs.generation
    }
}
