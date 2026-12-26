import Photos
import SuwopShell
import UniformTypeIdentifiers

extension ApplePhotosStore {
    /// Inspect memberships only. Smart albums are computed by Photos.
    func inspectRawPair(_ key: AssetKey) throws -> JSONValue {
        try validate(key)
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            throw SuwopError("写真ライブラリへのフルアクセスを確認できません。")
        }
        let source = try Self.fetch(key.assetID)
        let jpeg = PHAssetResource.assetResources(for: source).contains {
            Self.role($0) == .image && $0.contentType.conforms(to: .jpeg)
        }
        let found = PHAssetCollection.fetchAssetCollectionsContaining(source, with: .album, options: nil)
        let albums = (0 ..< found.count).map { found.object(at: $0) }
            .sorted { $0.localIdentifier < $1.localIdentifier }
            .map { album -> JSONValue in
                let editable = album.assetCollectionSubtype == .albumRegular &&
                    album.canPerform(.addContent) && album.canPerform(.removeContent) &&
                    album.canPerform(.rearrangeContent)
                return .object(["id": .string(album.localIdentifier), "editable": .bool(editable)])
            }
        return try .object([
            "source": .from(Self.trashFacts(source, scope: scope)),
            "jpeg": .bool(jpeg),
            "albums": .array(albums),
        ])
    }
}
