import Foundation
import Photos
import SuwopShell

/// Own identifiers only. Reading the current non-hidden inventory resolves
/// overlapping insert/update/remove events to the final state of each identifier.
struct AppleHistoryPage {
    let id = UUID().uuidString
    let token: String
    private let scope: String
    private let identifiers: [String]
    private(set) var offset = 0

    var changedKeys: Set<AssetKey> {
        Set(identifiers.map { AssetKey(provider: .apple, scope: scope, assetID: $0) })
    }

    init(library: PHPhotoLibrary, scope: String, token: PHPersistentChangeToken, limit: Int) throws {
        self.scope = scope
        var latest: PHPersistentChangeToken?
        var touched = Set<String>()
        var deletions = Set<String>()
        for change in try library.fetchPersistentChanges(since: token) {
            try Task.checkCancellation()
            let details = try change.changeDetails(for: .asset)
            for set in [
                details.deletedLocalIdentifiers,
                details.updatedLocalIdentifiers,
                details.insertedLocalIdentifiers,
            ] {
                for identifier in set {
                    touched.insert(identifier)
                    guard touched.count <= limit else { throw CancellationError() }
                }
            }
            deletions.formUnion(details.deletedLocalIdentifiers)
            latest = change.changeToken
        }
        guard let latest else { throw CancellationError() }
        self.token = try NSKeyedArchiver.archivedData(withRootObject: latest, requiringSecureCoding: true)
            .base64EncodedString()
        // Process removals before inserts. A later reinsert of the same
        // identifier is resolved by the current non-hidden fetch below.
        identifiers = deletions.sorted() + touched.subtracting(deletions).sorted()
    }

    private static func describe(_ ids: [String], scope: String) throws -> [AppleFacts] {
        try Task.checkCancellation()
        let fetched = PHAsset.fetchAssets(withLocalIdentifiers: ids, options: AppleScanCursor.options())
        var assets: [AppleFacts] = []
        for index in 0 ..< fetched.count {
            try Task.checkCancellation()
            let asset = fetched.object(at: index)
            guard !asset.isHidden else { continue }
            try assets.append(autoreleasepool {
                try ApplePhotosStore.facts(
                    asset, scope: scope, fullAccess: true, metadata: ApplePhotosStore.metadata(of: asset)
                )
            })
        }
        return assets
    }

    /// Keep each PhotoKit fetch local to its task. Only value records cross
    /// task boundaries. Bound concurrent metadata and resource queries to four.
    private static func records(_ ids: [String], scope: String) async throws -> [AppleFacts] {
        guard ids.count >= 32 else { return try describe(ids, scope: scope) }
        let width = (ids.count + 3) / 4
        return try await withThrowingTaskGroup(of: (Int, [AppleFacts]).self) { group in
            for start in stride(from: 0, to: ids.count, by: width) {
                let chunk = Array(ids.dropFirst(start).prefix(width))
                group.addTask {
                    try (start, describe(chunk, scope: scope))
                }
            }
            var groups: [(Int, [AppleFacts])] = []
            for try await chunk in group {
                groups.append(chunk)
            }
            return groups.sorted { $0.0 < $1.0 }.flatMap(\.1)
        }
    }

    mutating func next(_ limit: Int) async throws -> JSONValue {
        try Task.checkCancellation()
        guard (1 ... 256).contains(limit),
              PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else { throw CancellationError() }
        let ids = Array(identifiers.dropFirst(offset).prefix(limit))
        let records = try await ApplePhotosStore.describeBatch(Self.records(ids, scope: scope).markingSelfies())
        try Task.checkCancellation()
        var absent = Set(ids)
        for record in records {
            guard absent.remove(record.asset.key.assetID) != nil else { throw CancellationError() }
        }
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else { throw CancellationError() }
        let page = try JSONValue.object([
            "assets": .from(records.map(\.asset)), "metadata": .from(records.metadata),
            "absent": .from(absent.sorted()),
            "done": .bool(offset + ids.count == identifiers.count),
        ])
        if try Wire.encoder().encode(page).count > AppleScanCursor.payloadBytes {
            guard ids.count > 1 else { throw SuwopError("写真の情報が受け渡し上限を超えました。") }
            return try await next(ids.count / 2)
        }
        offset += ids.count
        return page
    }
}
