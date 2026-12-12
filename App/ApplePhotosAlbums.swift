import Foundation
import Photos
import SuwopShell

extension ApplePhotosStore {
    func albums() async throws -> AlbumSnapshot {
        let status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        guard status == .authorized || status == .limited else {
            throw SuwopError("アルバムの読み取り権限がありません。")
        }
        let scope = scope
        let full = status == .authorized
        let worker = Task.detached(priority: .userInitiated) {
            try Self.collectionSnapshot(scope: scope, full: full)
        }
        return try await withTaskCancellationHandler { try await worker.value } onCancel: { worker.cancel() }
    }

    func createAlbum(title: String) async throws -> StoredAlbum {
        try Self.requireAlbumAccess()
        try Task.checkCancellation()
        let result: Result<String, Error> = try await NativeChange.perform {
            do {
                try Self.requireAlbumAccess()
                let request = PHAssetCollectionChangeRequest.creationRequestForAssetCollection(withTitle: title)
                return .success(request.placeholderForCreatedAssetCollection.localIdentifier)
            } catch { return .failure(error) }
        } submit: { changes, completion in
            PHPhotoLibrary.shared().performChanges(changes, completionHandler: completion)
        }
        let identifier = try result.get()
        try Self.requireAlbumAccess()
        return try Self.describeAlbum(Self.fetchAlbum(identifier), scope: scope, full: true)
    }

    func editAlbum(_ key: AlbumKey, edit: AlbumEdit, expectedMembership: AlbumMembershipExpectation?) async throws {
        guard key.provider == .apple, key.scope == scope else {
            throw SuwopError("別の Apple Photos ライブラリです。")
        }
        for asset in edit.keys {
            try validate(asset)
        }
        try Self.requireAlbumAccess()
        try Task.checkCancellation()
        if edit.action == .add || edit.action == .remove {
            guard let expectedMembership else { throw SuwopError("アルバムの所属を確認できません。") }
            try await Self.editAlbumMembership(key, edit: edit, expectedMembership: expectedMembership)
            return
        }
        let result: Result<Void, Error> = try await NativeChange.perform {
            do {
                try Self.applyAlbumEdit(key, edit: edit)
                return .success(())
            } catch { return .failure(error) }
        } submit: { changes, completion in
            PHPhotoLibrary.shared().performChanges(changes, completionHandler: completion)
        }
        try result.get()
    }

    private nonisolated static func applyAlbumEdit(_ key: AlbumKey, edit: AlbumEdit) throws {
        try requireAlbumAccess()
        let album = try fetchAlbum(key.albumID)
        let operation: PHCollectionEditOperation = switch edit.action {
        case .add: .addContent
        case .remove: .removeContent
        case .rename: .rename
        case .delete: .delete
        }
        guard album.canPerform(operation) else {
            throw SuwopError("このアルバムでは選択した操作を実行できません。")
        }
        switch edit.action {
        case .delete:
            // Delete only the collection. Never create an asset deletion request.
            PHAssetCollectionChangeRequest.deleteAssetCollections([album] as NSArray)
        case .rename:
            guard let title = edit.title else { throw SuwopError("アルバム名がありません。") }
            try albumChange(album).title = title
        case .add, .remove:
            throw SuwopError("アルバムの所属を確認できません。")
        }
    }

    private nonisolated static func editAlbumMembership(
        _ key: AlbumKey, edit: AlbumEdit, expectedMembership: AlbumMembershipExpectation
    ) async throws {
        try await performWitnessedChange {
            try requireAlbumAccess()
            let album = try? fetchAlbum(key.albumID)
            let options = PHFetchOptions()
            options.includeHiddenAssets = true
            options.includeAllBurstAssets = true
            let members = album.map { PHAsset.fetchAssets(in: $0, options: options) }
            let memberIDs: Set<String> = if let members {
                Set((0 ..< members.count).map { members.object(at: $0).localIdentifier })
            } else {
                []
            }
            let assets = edit.keys.compactMap { try? fetch($0.assetID) }
            let observed = assets.map { asset in
                AppleAlbumMemberObservation(
                    isMember: memberIDs.contains(asset.localIdentifier),
                    key: AssetKey(provider: .apple, scope: key.scope, assetID: asset.localIdentifier)
                )
            }
            let observedAlbum = album.map { AlbumKey(provider: .apple, scope: key.scope, albumID: $0.localIdentifier) }
            return try ((album, members, assets), .object([
                "type": .string("albumMembership"),
                "album": .from(key),
                "observedAlbum": .from(observedAlbum),
                "keys": .from(edit.keys),
                "expectedMembership": .from(expectedMembership),
                "observed": .from(observed),
            ]))
        } apply: { prepared in
            let (album, members, assets) = prepared
            let operation: PHCollectionEditOperation = edit.action == .add ? .addContent : .removeContent
            guard let album, let members, album.canPerform(operation) else {
                throw SuwopError("このアルバムでは選択した操作を実行できません。")
            }
            let request = try albumChange(album, members: members)
            if edit.action == .add {
                request.addAssets(assets as NSArray)
            } else {
                request.removeAssets(assets as NSArray)
            }
        } submit: { changes, completion in
            PHPhotoLibrary.shared().performChanges(changes, completionHandler: completion)
        }
    }

    private nonisolated static func albumChange(
        _ album: PHAssetCollection, members: PHFetchResult<PHAsset>? = nil
    ) throws -> PHAssetCollectionChangeRequest {
        let fetched = members ?? PHAsset.fetchAssets(in: album, options: nil)
        guard let request = PHAssetCollectionChangeRequest(for: album, assets: fetched) else {
            throw SuwopError("アルバムの変更要求を作成できません。")
        }
        return request
    }

    private nonisolated static func requireAlbumAccess() throws {
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
            throw SuwopError("アルバムの変更には写真ライブラリへのフルアクセスが必要です。")
        }
    }

    private nonisolated static func fetchAlbum(_ identifier: String) throws -> PHAssetCollection {
        guard let album = PHAssetCollection.fetchAssetCollections(withLocalIdentifiers: [identifier], options: nil)
            .firstObject,
            album.localIdentifier == identifier, album.assetCollectionType == .album
        else {
            throw SuwopError("アルバムが見つからないか、アクセス権限がありません。")
        }
        return album
    }

    nonisolated static func describeAlbum(
        _ album: PHAssetCollection,
        scope: String,
        full: Bool,
        includeMembers: Bool = true
    ) -> StoredAlbum {
        let options = PHFetchOptions()
        options.includeHiddenAssets = false
        options.includeAllBurstAssets = true
        let assets = PHAsset.fetchAssets(in: album, options: options)
        let keys = (0 ..< (includeMembers ? assets.count : 0)).map {
            AssetKey(provider: .apple, scope: scope, assetID: assets.object(at: $0).localIdentifier)
        }
        return StoredAlbum(
            key: AlbumKey(provider: .apple, scope: scope, albumID: album.localIdentifier),
            members: keys,
            permissions: AlbumPermissions(
                add: full && album.canPerform(.addContent),
                delete: full && album.canPerform(.delete),
                remove: full && album.canPerform(.removeContent),
                rename: full && album.canPerform(.rename)
            ),
            title: album.localizedTitle ?? "アルバム"
        )
    }
}
