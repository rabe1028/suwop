import Photos
import SuwopShell

extension ApplePhotosStore {
    func metadataObservation(_ keys: [AssetKey]) throws -> [AppleDescription] {
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            throw SuwopError("メタデータの確認には Apple Photos のフルアクセスが必要です。")
        }
        try keys.forEach(validate)
        let selfies = Self.selfies(among: keys.map(\.assetID))
        return try keys.map { key in
            try Self.observed(Self.fetch(key.assetID), scope: scope, isSelfie: selfies.contains(key.assetID))
        }
    }

    /// A scan page shortens long texts. An undo needs all of them, so this reading stays whole.
    private nonisolated static func observed(
        _ asset: PHAsset, scope: String, isSelfie: Bool
    ) throws -> AppleDescription {
        var metadata = metadata(of: asset)
        if isSelfie {
            metadata?.kinds.append(.selfies)
        }
        return try AppleDescription(
            asset: describe(asset, scope: scope, fullAccess: true), metadata: metadata
        )
    }
}
