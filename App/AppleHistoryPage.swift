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
    private var offset = 0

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

    mutating func next(_ limit: Int) throws -> JSONValue {
        try Task.checkCancellation()
        guard (1 ... 256).contains(limit),
              PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else { throw CancellationError() }
        let ids = Array(identifiers.dropFirst(offset).prefix(limit))
        let fetched = PHAsset.fetchAssets(withLocalIdentifiers: ids, options: AppleScanCursor.options())
        var absent = Set(ids)
        var assets: [StoredAsset] = []
        for index in 0 ..< fetched.count {
            try Task.checkCancellation()
            let asset = fetched.object(at: index)
            guard !asset.isHidden else { continue }
            guard absent.remove(asset.localIdentifier) != nil else { throw CancellationError() }
            try assets.append(autoreleasepool {
                try ApplePhotosStore.describe(asset, scope: scope, fullAccess: true)
            })
        }
        guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else { throw CancellationError() }
        let page = try JSONValue.object([
            "assets": .from(assets), "absent": .from(absent.sorted()),
            "done": .bool(offset + ids.count == identifiers.count),
        ])
        if try Wire.encoder().encode(page).count > AppleScanCursor.payloadBytes {
            guard ids.count > 1 else { throw SuwopError("写真の情報が受け渡し上限を超えました。") }
            return try next(ids.count / 2)
        }
        offset += ids.count
        return page
    }
}
