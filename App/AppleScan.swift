import Foundation
import Photos
import SuwopShell

extension [AppleDescription] {
    var metadata: [AssetMetadataEntry] {
        compactMap { record in
            record.metadata.map { AssetMetadataEntry(key: record.asset.key, metadata: $0) }
        }
    }
}

/// A fetch result never leaves this actor. Only an outstanding scan holds one.
actor AppleScanCursor {
    static let payloadBytes = 511 * 1024

    private struct Cursor {
        let id = UUID().uuidString
        let scope: String
        let status: PHAuthorizationStatus
        let assets: PHFetchResult<PHAsset>
        var offset = 0

        func validate() throws {
            try Task.checkCancellation()
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == status else { throw CancellationError() }
        }

        mutating func read(_ limit: Int) throws -> [AppleDescription] {
            try validate()
            guard (1 ... 256).contains(limit) else { throw CancellationError() }
            var records: [AppleFacts] = []
            for index in offset ..< min(assets.count, offset + limit) {
                try Task.checkCancellation()
                try records.append(autoreleasepool {
                    let asset = assets.object(at: index)
                    return try ApplePhotosStore.facts(
                        asset,
                        scope: scope,
                        fullAccess: status == .authorized,
                        metadata: ApplePhotosStore.metadata(of: asset)
                    )
                })
            }
            offset += records.count
            try validate()
            return try ApplePhotosStore.describeBatch(records.markingSelfies())
        }
    }

    private var current: Cursor?
    private var delta: AppleHistoryPage?

    /// A burst member enumerated by the scan must also resolve by ID.
    /// Only explicit visibility reconciliation can inspect hidden assets.
    static func identifierOptions() -> PHFetchOptions {
        let options = PHFetchOptions()
        options.includeHiddenAssets = false
        options.includeAllBurstAssets = true
        return options
    }

    static func options() -> PHFetchOptions {
        let options = identifierOptions()
        options.predicate = NSPredicate(
            format: "mediaType == %d OR mediaType == %d",
            PHAssetMediaType.image.rawValue,
            PHAssetMediaType.video.rawValue
        )
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        options.prefetchAssetExtendedMetadata = true
        return options
    }

    func changes(scope: String, since: String, maxChanges: Int) throws -> (JSONValue, Set<AssetKey>?) {
        let response = try readChanges(scope: scope, since: since, maxChanges: maxChanges)
        if response["type"].string == "fullRequired" {
            return (response, nil)
        }
        return (response, delta?.changedKeys ?? [])
    }

    private func readChanges(scope: String, since: String, maxChanges: Int) throws -> JSONValue {
        current = nil
        delta = nil
        try Task.checkCancellation()
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized,
              let data = Data(base64Encoded: since),
              let token = try? NSKeyedUnarchiver.unarchivedObject(ofClass: PHPersistentChangeToken.self, from: data)
        else { return .object(["type": .string("fullRequired")]) }
        let library = PHPhotoLibrary.shared()
        if library.currentChangeToken == token {
            try Task.checkCancellation()
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else {
                return .object(["type": .string("fullRequired")])
            }
            return .object(["type": .string("unchanged")])
        }
        guard let page = try? AppleHistoryPage(library: library, scope: scope, token: token, limit: maxChanges) else {
            try Task.checkCancellation()
            return .object(["type": .string("fullRequired")])
        }
        try Task.checkCancellation()
        delta = page
        return .object(["type": .string("delta"), "scan": .string(page.id), "token": .string(page.token)])
    }

    func open(
        scope: String,
        status: PHAuthorizationStatus,
        limit: Int,
        checkpoint: (@Sendable (AssetKey) async throws -> Void)?
    ) async throws -> JSONValue {
        current = nil
        guard status == .authorized || status == .limited else {
            throw SuwopError("Apple Photos の読み取り権限がありません。設定から写真へのアクセスを許可してください。")
        }
        delta = nil
        let options = Self.options()
        let token = status == .authorized ? try? NSKeyedArchiver.archivedData(
            withRootObject: PHPhotoLibrary.shared().currentChangeToken, requiringSecureCoding: true
        ) : nil
        var cursor = Cursor(scope: scope, status: status, assets: PHAsset.fetchAssets(with: options))
        var records = try cursor.read(checkpoint == nil ? limit : 1)
        if let checkpoint, let first = records.first {
            try await checkpoint(first.asset.key)
            if limit > 1 {
                records += try cursor.read(limit - 1)
            }
        }
        let total = cursor.assets.count
        let scanID = cursor.id
        let result = try Self.boundedPage(&records, offset: &cursor.offset) { batch, end in
            let first = LibrarySnapshot(
                provider: .apple,
                scope: scope,
                assets: batch.map(\.asset),
                access: status == .authorized ? .full : .limited,
                scannedAt: Date()
            )
            guard case var .object(fields) = try JSONValue.from(first) else { throw CancellationError() }
            fields["metadata"] = try .from(batch.metadata)
            if let token {
                fields["token"] = .string(token.base64EncodedString())
            }
            if end < total {
                fields["scan"] = .string(scanID)
            }
            return .object(fields)
        }
        try cursor.validate()
        if cursor.offset < cursor.assets.count {
            current = cursor
        }
        return result
    }

    /// Leave space for the bridge envelope. A trimmed suffix is read again
    /// from the same immutable fetch result on the next request.
    static func boundedPage(
        _ records: inout [AppleDescription],
        offset: inout Int,
        encode: ([AppleDescription], Int) throws -> JSONValue
    ) throws -> JSONValue {
        while true {
            try Task.checkCancellation()
            let page = try encode(records, offset)
            if try Wire.encoder().encode(page).count <= payloadBytes {
                return page
            }
            guard records.count > 1 else { throw SuwopError("写真の情報が受け渡し上限を超えました。") }
            let trim = records.count / 2
            offset -= trim
            records.removeLast(trim)
        }
    }

    func next(_ id: String, limit: Int) async throws -> JSONValue {
        if var history = delta, history.id == id {
            let start = history.offset
            let page = try await history.next(limit)
            // A concurrent close, replacement or next must not revive a cursor.
            guard delta?.id == id, delta?.offset == start else { throw CancellationError() }
            delta = history
            return page
        }
        guard var cursor = current, cursor.id == id else { throw CancellationError() }
        var records = try cursor.read(limit)
        let total = cursor.assets.count
        let result = try Self.boundedPage(&records, offset: &cursor.offset) { batch, end in
            try .object([
                "assets": .from(batch.map(\.asset)), "metadata": .from(batch.metadata),
                "done": .bool(end == total),
            ])
        }
        try cursor.validate()
        current = cursor
        return result
    }

    func close(_ id: String) throws {
        if delta?.id == id {
            delta = nil
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else { throw CancellationError() }
            return
        }
        guard let cursor = current, cursor.id == id else { throw CancellationError() }
        current = nil
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == cursor.status else { throw CancellationError() }
    }
}
