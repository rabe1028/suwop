import Foundation
import Photos
import SuwopShell
import UniformTypeIdentifiers

extension ApplePhotosStore {
    func rawReplacement(_ data: JSONValue, permit: NativeSubmissionPermit) async throws -> JSONValue {
        let source = try data["source"].decode(AssetKey.self)
        let replacement = try data["replacement"].decode(AssetKey?.self)
        try validate(source)
        if let replacement {
            try validate(replacement)
        }
        let scope = scope
        let action = data["action"].string
        if action == "inspect" {
            return try Self.rawReplacementObservation(source: source, replacement: replacement).value
        }
        guard action == "create" || action == "delete" else {
            throw SuwopError("RAW 置換の操作が不正です。")
        }
        let creation: (file: TransferFile, filename: String)? = if action == "create" {
            try Self.rawReplacementFile(data)
        } else {
            nil
        }
        let expected = data["expected"]
        let outcome: NativeChangeOutcome<Result<JSONValue, Error>> =
            await NativeMutationSubmission.performOutcome(permit: permit) {
                Result {
                    let fresh = try Self.rawReplacementObservation(
                        source: source, replacement: replacement, preparingInsertion: creation != nil
                    )
                    _ = try CoreBridge.utility(32, input: .object(["expected": expected, "fresh": fresh.value]))
                    if let creation {
                        let identifier = try Self.createRawReplacement(
                            creation.file, filename: creation.filename, observation: fresh
                        )
                        return try .from(AssetKey(provider: .apple, scope: scope, assetID: identifier))
                    }
                    PHAssetChangeRequest.deleteAssets([fresh.source] as NSArray)
                    return .bool(true)
                }
            } submit: { changes, completion in
                PHPhotoLibrary.shared().performChanges(changes, completionHandler: completion)
            }
        switch outcome {
        case let .applied(result): return try result.get()
        case let .notApplied(error): return .object(["notApplied": .string(error)])
        case let .unknown(error): throw SuwopError(error)
        }
    }

    private nonisolated static func rawReplacementFile(_ data: JSONValue) throws -> (
        file: TransferFile, filename: String
    ) {
        guard let filename = data["jpegName"].string, !filename.isEmpty else {
            throw SuwopError("置換用 JPEG のファイル名を確認できません。")
        }
        return try (data["file"].decode(TransferFile.self), filename)
    }

    private struct RawReplacementAlbum {
        let insertion: PHAssetCollectionChangeRequest?
        let sourceIndex: Int?
        let value: JSONValue
    }

    private struct RawReplacementObservation {
        let source: PHAsset
        let albums: [RawReplacementAlbum]
        let value: JSONValue
    }

    private nonisolated static func rawReplacementObservation(
        source: AssetKey, replacement: AssetKey?, preparingInsertion: Bool = false
    ) throws -> RawReplacementObservation {
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            throw SuwopError("写真ライブラリへのフルアクセスを確認できません。")
        }
        let nativeSource = try fetchFacts(source.assetID)
        let nativeReplacement = try replacement.map { try fetchFacts($0.assetID) }
        guard nativeSource.localIdentifier == source.assetID,
              nativeReplacement?.localIdentifier == replacement?.assetID
        else {
            throw SuwopError("写真の識別子を確認できません。")
        }
        let jpeg = PHAssetResource.assetResources(for: nativeSource).first {
            role($0) == .image && $0.contentType.conforms(to: .jpeg)
        }
        let albums = try rawReplacementAlbums(
            source: nativeSource, replacement: nativeReplacement, preparingInsertion: preparingInsertion
        )
        let value: JSONValue = try .object([
            "source": .from(trashFacts(nativeSource, scope: source.scope)),
            "replacement": .from(nativeReplacement.map { try trashFacts($0, scope: source.scope) }),
            "jpeg": .bool(jpeg != nil),
            "albums": .array(albums.map(\.value)),
        ])
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            throw SuwopError("読み取り中に写真へのアクセス権限が変わりました。")
        }
        return RawReplacementObservation(
            source: nativeSource,
            albums: albums,
            value: value
        )
    }

    private nonisolated static func rawReplacementAlbums(
        source: PHAsset, replacement: PHAsset?, preparingInsertion: Bool
    ) throws -> [RawReplacementAlbum] {
        let sourceAlbums = rawReplacementMemberships(source)
        let replacementAlbums = replacement.map(rawReplacementMemberships) ?? [:]
        let albums = sourceAlbums.merging(replacementAlbums) { original, _ in original }
        let options = PHFetchOptions()
        options.includeHiddenAssets = true
        options.includeAllBurstAssets = true
        return try albums.values.sorted { $0.localIdentifier < $1.localIdentifier }.map { album in
            let identifier = album.localIdentifier
            let members = PHAsset.fetchAssets(in: album, options: options)
            let identifiers = (0 ..< members.count).map { members.object(at: $0).localIdentifier }
            let sourceIndex = identifiers.firstIndex(of: source.localIdentifier)
            let replacementIndex = replacement.flatMap { identifiers.firstIndex(of: $0.localIdentifier) }
            guard (sourceIndex != nil) == (sourceAlbums[identifier] != nil),
                  (replacementIndex != nil) == (replacementAlbums[identifier] != nil),
                  Set(identifiers).count == identifiers.count
            else {
                throw SuwopError("アルバム内の写真の順序を確認できません。")
            }
            let order = identifiers.filter { $0 != replacement?.localIdentifier }
            let bytes = try JSONEncoder().encode(order)
            guard let text = String(data: bytes, encoding: .utf8) else { throw CancellationError() }
            let digest = try CoreBridge.utility(31, input: .string(text)).decode(String.self)
            let editable = album.assetCollectionSubtype == .albumRegular &&
                album.canPerform(.addContent) &&
                album.canPerform(.removeContent) &&
                album.canPerform(.rearrangeContent)
            let value: JSONValue = try .object([
                "id": .string(identifier),
                "editable": .bool(editable),
                "smart": .bool(false),
                "source": .from(sourceIndex),
                "replacement": .from(replacementIndex),
                "order": .string(digest),
            ])
            let insertion = preparingInsertion ? PHAssetCollectionChangeRequest(for: album, assets: members) : nil
            return RawReplacementAlbum(insertion: insertion, sourceIndex: sourceIndex, value: value)
        }
    }

    private nonisolated static func rawReplacementMemberships(_ asset: PHAsset) -> [String: PHAssetCollection] {
        // Smart albums are computed views with no explicit membership to preserve.
        let found = PHAssetCollection.fetchAssetCollectionsContaining(asset, with: .album, options: nil)
        var result: [String: PHAssetCollection] = [:]
        for index in 0 ..< found.count {
            let album = found.object(at: index)
            result[album.localIdentifier] = album
        }
        return result
    }

    private nonisolated static func createRawReplacement(
        _ file: TransferFile, filename: String, observation: RawReplacementObservation
    ) throws -> String {
        // Prepare every album change request before recording any native write.
        let requests = try observation.albums.map { membership in
            guard let index = membership.sourceIndex,
                  let request = membership.insertion
            else {
                throw SuwopError("アルバム内の置換位置を確保できません。")
            }
            return (request, IndexSet(integer: index + 1))
        }
        let request = PHAssetCreationRequest.forAsset()
        guard let placeholder = request.placeholderForCreatedAsset else {
            throw SuwopError("置換写真の識別子を取得できません。")
        }
        request.creationDate = observation.source.creationDate
        request.location = observation.source.location
        request.isFavorite = observation.source.isFavorite
        let options = PHAssetResourceCreationOptions()
        options.originalFilename = filename
        options.shouldMoveFile = false
        request.addResource(with: .photo, fileURL: URL(fileURLWithPath: file.path), options: options)
        for (album, index) in requests {
            album.insertAssets([placeholder] as NSArray, at: index)
        }
        return placeholder.localIdentifier
    }
}
