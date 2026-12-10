import Foundation
import Photos
import SuwopShell

/// Raster staging is private to the shell. A staged ID is not a viewing permit;
/// every delivery checks the live Rust projection and the local revocation epoch.
@MainActor final class ProtectedNativeAccess {
    private typealias Binding = StagedRasterBinding<PrivateRasterScope>

    let authentication = DeviceOwnerAuthentication()
    private let raster = StagedRasterAuthority<PrivateRasterScope, Void>()
    private var currentView: (@MainActor () async throws -> ProtectedView)?
    private var challengeID: String?
    private var sceneID: String?
    private var phase: ProtectionScenePhase = .background
    private var expectedRequestID: String?
    #if SUWOP_VRT
        var imageEffect: (@MainActor (StagedImageTicket) async throws -> (PlatformImage, StoredAsset?))?
    #endif

    func configure(runtime: RustRuntime) {
        currentView = { try await runtime.snapshot().view.protectedView }
    }

    func invalidate(cancelAuthentication: Bool) {
        expectedRequestID = nil
        raster.invalidate()
        if cancelAuthentication {
            challengeID = nil
            authentication.cancel()
        }
    }

    /// Selection arrives before Rust's async effect pump; Rust still owns eligibility.
    func expectImageRequest(_ requestID: String) {
        expectedRequestID = requestID
        raster.select(requestID)
    }

    func prepareChallenge(id: String, sceneID: String) {
        challengeID = id
        self.sceneID = sceneID
        phase = .active
    }

    func sceneChanged(id: String, phase: ProtectionScenePhase) {
        guard sceneID == id else { return }
        self.phase = phase
        if phase != .active {
            invalidate(cancelAuthentication: phase == .background)
        }
    }

    func authenticate(_ challenge: ProtectedChallenge) async -> ProtectedAuthResult {
        let permitted = challengeID == challenge.challengeID && sceneID == challenge.sceneID && phase != .background
        var success = false
        if permitted {
            success = await authentication.authenticate(reason: challenge.purpose == .view ?
                "このアプリで保護した写真を表示します" : "この写真をこのアプリ内で保護します")
        }
        let current = challengeID == challenge.challengeID && sceneID == challenge.sceneID && phase != .background
        return ProtectedAuthResult(
            challengeID: challenge.challengeID,
            outcome: !current ? .cancelled : success ? .success : authentication.lastOutcome,
            sceneID: challenge.sceneID,
            scope: challenge.scope
        )
    }

    func read(
        _ ticket: StagedImageTicket, authority: ProtectedImageAuthority, http: HTTPExecutor
    ) async throws -> StagedImageResult {
        let binding = Binding(ticket, scope: .init(entryID: authority.entryID, grantID: authority.grantID))
        if let expectedRequestID {
            guard expectedRequestID == ticket.requestID else { throw CancellationError() }
        } else {
            raster.select(ticket.requestID, cancelPrevious: false)
        }
        return try await raster.read(binding, context: (), admission: .checkBeforeValidation) {
            _ = try await self.validate(binding)
        } requireCurrent: { _ in
            try raster.requireSelection(ticket.requestID)
        } fetch: {
            let (image, fresh) = try await self.fetch(ticket, authority: authority, http: http)
            return StagedRaster(image: image, access: .protected(fresh))
        }
    }

    func publish(
        _ ticket: StagedImageTicket, authority: ProtectedImageAuthority, stagedID: String
    ) async throws -> StagedImageResult {
        let binding = Binding(ticket, scope: .init(entryID: authority.entryID, grantID: authority.grantID))
        return try await raster.publish(binding, stagedID: stagedID) {
            _ = try await validate(binding)
        } result: { stage in
            try raster.requireSelection(ticket.requestID)
            #if SUWOP_VRT
                if imageEffect != nil {
                    return stage.result(stagedID: stagedID)
                }
            #endif
            if ticket.key.provider == .apple {
                guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
                    throw CancellationError()
                }
                let fresh = try ApplePhotosStore.describe(
                    ApplePhotosStore.fetch(ticket.key.assetID), scope: ticket.key.scope, fullAccess: true
                )
                return StagedImageResult(
                    freshAppleAsset: fresh, fullAccess: true, requestID: ticket.requestID, stagedID: stagedID
                )
            }
            return stage.result(stagedID: stagedID)
        }
    }

    func image(_ access: ProtectedImageAccess, sceneID: String) async throws -> PlatformImage {
        guard access.sceneID == sceneID else { throw CancellationError() }
        try raster.requireSelection(access.requestID)
        return try await raster.image(stagedID: access.stagedID, requireRetained: false) {
            $0.requestID == access.requestID && $0.scope.entryID == access.entryID &&
                $0.scope.grantID == access.grantID && $0.sceneID == sceneID && $0.generation == access.generation
        } validate: { stage in
            let view = try await validate(stage.binding)
            guard view.image?.stagedID == access.stagedID, view.image?.requestID == access.requestID else {
                throw CancellationError()
            }
        }
    }

    func release(grantID: String?) {
        if let grantID {
            if raster.activeSelection?.scope.grantID == grantID {
                raster.select(nil)
                expectedRequestID = nil
            }
            raster.release { $0.scope.grantID == grantID }
        } else {
            expectedRequestID = nil
            raster.invalidate()
        }
    }

    func release(stagedID: String) {
        raster.release(stagedID: stagedID)
    }

    #if SUWOP_VRT
        var stagingCount: Int {
            raster.stagingCount
        }

        var latestRequestID: String? {
            expectedRequestID ?? raster.latestRequestID
        }

        var activeRequestID: String? {
            raster.activeRequestID
        }
    #endif

    @discardableResult private func validate(_ binding: Binding) async throws -> ProtectedView {
        guard phase == .active, sceneID == binding.sceneID, challengeID == binding.scope.grantID,
              let currentView else { throw CancellationError() }
        let captured = raster.epoch
        let view = try await currentView()
        guard raster.epoch == captured, view.state == .open, view.purpose == .view,
              view.grantID == binding.scope.grantID, view.generation == binding.generation,
              view.sceneID == binding.sceneID,
              view.entries?.contains(where: {
                  $0.id == binding.scope.entryID && $0.asset?.key == binding.key
                      && $0.asset?.revision == binding.revision
              }) == true
        else { throw CancellationError() }
        return view
    }

    private func fetch(
        _ ticket: StagedImageTicket, authority: ProtectedImageAuthority, http: HTTPExecutor
    ) async throws -> (PlatformImage, StoredAsset?) {
        #if SUWOP_VRT
            if let imageEffect {
                return try await imageEffect(ticket)
            }
        #endif
        if ticket.key.provider == .apple {
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
                throw SuwopError("写真へのアクセスを確認できません。")
            }
            let store = ApplePhotosStore(scope: ticket.key.scope)
            let image = try await store.thumbnail(
                ticket.key, edge: authority.kind == .preview ? 2048 : 360, preview: authority.kind == .preview
            )
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
                throw SuwopError("写真へのアクセスが変わりました。")
            }
            let fresh = try ApplePhotosStore.describe(
                ApplePhotosStore.fetch(ticket.key.assetID), scope: ticket.key.scope, fullAccess: true
            )
            return (image, fresh)
        }
        guard let request = authority.remoteRequest else { throw SuwopError("写真の読み取り要求がありません。") }
        let bytes = try await http.thumbnail(request)
        guard let image = PlatformImage(data: bytes) else { throw SuwopError("写真を表示できません。") }
        return (image, nil)
    }
}
