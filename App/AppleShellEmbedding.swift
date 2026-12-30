import CoreGraphics
import Foundation
import SuwopShell

extension AppleShell {
    func embeddingImage(
        _ job: EmbeddingJob,
        immich: ImmichConnection?
    ) async throws -> EmbeddingPatches {
        guard let dimensions = UInt32(exactly: job.model.dimensions) else { throw SuwopError("モデルの次元数が不正です。") }
        let spec = try await localStore.inferenceSpec(dimensions: dimensions)
        return try await withAnalysisImage(job.asset, edge: Int(spec.imageEdge), immich: immich) { encoded in
            try await EmbeddingPatches.prepare(
                encoded(),
                maxPatches: Int(spec.maxPatches),
                patchSize: Int(spec.patchSize),
                pooling: Int(spec.poolingKernel)
            )
        }
    }

    /// Small print is lost at the size the embeddings use.
    func analysisPicture(_ asset: StoredAsset, immich: ImmichConnection?) async throws -> CGImage {
        if asset.key.provider == .immich, immich == nil {
            throw PreviewLoadError.missingConnection
        }
        return try await withAnalysisImage(asset, edge: 1024, immich: immich) { encoded in
            do {
                return try await Self.decoded(encoded(), edge: 1024)
            } catch is SuwopError {
                throw PreviewLoadError.invalidImage
            }
        }
    }

    /// The checks around a picture, for work that needs only what the catalog holds about the photo.
    func confirmAnalysis(of asset: StoredAsset, immich: ImmichConnection?) async throws {
        let context = beginWorkflow()
        let key = asset.key
        let revision = try await ordinaryContent.validate(keys: [key], context: context)
        if key.provider == .apple {
            try await confirmUnchanged(asset)
        } else {
            guard let immich, immich.scope == key.scope else { throw PreviewLoadError.missingConnection }
            try await localStore.validateEmbeddingInput(expected: asset, fresh: asset, connection: immich.settings)
        }
        _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
    }

    private func confirmUnchanged(_ asset: StoredAsset) async throws {
        let current = try await ApplePhotosStore.described(asset.key, fullAccess: false)
        try await localStore.validateEmbeddingInput(expected: asset, fresh: current)
    }

    @concurrent private nonisolated static func decoded(_ bytes: Data, edge: Int) async throws -> CGImage {
        try PreviewDecoder.image(bytes, edge: edge)
    }

    private func withAnalysisImage<Value>(
        _ asset: StoredAsset,
        edge: Int,
        immich: ImmichConnection?,
        prepare: @MainActor (_ encoded: () throws -> Data) async throws -> Value
    ) async throws -> Value {
        let context = beginWorkflow()
        let key = asset.key
        let revision = try await ordinaryContent.validate(keys: [key], context: context)
        try Task.checkCancellation()
        let value: Value
        if key.provider == .apple {
            let native = try await analysisThumbnail(asset, edge: edge, context: context, revision: revision)
            value = try await prepare { try Self.jpeg(native) }
        } else {
            let bytes = try await analysisPreview(asset, immich: immich, context: context, revision: revision)
            value = try await prepare { bytes }
        }
        _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
        return value
    }

    private func analysisThumbnail(
        _ asset: StoredAsset, edge: Int, context: ContentPresentationContext, revision: String?
    ) async throws -> PlatformImage {
        let key = asset.key
        let store = embeddingAppleStore(scope: key.scope)
        try await confirmUnchanged(asset)
        _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
        let native = try await store.thumbnail(key, edge: CGFloat(edge), preview: true)
        try await confirmUnchanged(asset)
        return native
    }

    private static func jpeg(_ native: PlatformImage) throws -> Data {
        #if os(iOS)
            // Keep UIImage orientation metadata until ImageIO applies its thumbnail transform.
            guard let image = native.cgImage, image.width <= 1024, image.height <= 1024,
                  let bytes = native.jpegData(compressionQuality: 0.9)
            else {
                throw SuwopError("解析用画像を取得できません。")
            }
            return bytes
        #else
            guard let image = native.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
                throw SuwopError("解析用画像を取得できません。")
            }
            return try EmbeddingImage.jpeg(image)
        #endif
    }

    private func analysisPreview(
        _ asset: StoredAsset, immich: ImmichConnection?, context: ContentPresentationContext, revision: String?
    ) async throws -> Data {
        let key = asset.key
        guard key.provider == .immich, let immich, immich.scope == key.scope else {
            throw SuwopError("保存先に再接続してください。")
        }
        let connection = immich.settings
        try await localStore.validateEmbeddingInput(expected: asset, fresh: asset, connection: connection)
        let request = try await scopedImmichThumbnailRequest(
            key,
            binding: immich,
            context: context,
            revision: revision,
            preview: true
        )
        _ = try await ordinaryContent.validate(keys: [key], context: context, expectedRevision: revision)
        let bytes = try await embeddingThumbnail(request)
        try await localStore.validateEmbeddingInput(expected: asset, fresh: asset, connection: connection)
        return bytes
    }
}
