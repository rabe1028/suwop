import Foundation
import SuwopShell

struct AuthorizationCatalog {
    let scope: String
    let access: ScanAccess
    let scannedAt: Date?
    let keys: [AssetKey]
    let records: [String]
    let journal: [String]

    init(root: URL, runtime: RustRuntime) async throws {
        let db = CatalogWitness(root: root)
        let scopes = try db.rows("SELECT name FROM scope WHERE provider=0")
        guard let name = scopes.first, scopes.count == 1,
              try db.first("SELECT body FROM kv WHERE key='apple.scope'", as: String.self) == name
        else { throw SuwopError("Missing fixture scope") }
        scope = name
        access = try await runtime.query.librarySummary().appleAccess
        scannedAt = try db.rows("SELECT scanned_at FROM scope WHERE provider=0 AND scanned_at IS NOT NULL")
            .first.flatMap(Double.init).map(Date.init(timeIntervalSince1970:))
        keys = try db
            .rows(
                "SELECT native_id FROM asset JOIN scope ON scope.id=asset.scope_id WHERE provider=0 ORDER BY native_id"
            )
            .map {
                AssetKey(provider: .apple, scope: name, assetID: $0)
            }
        records = try db.rows("""
        SELECT json_array(a.native_id,a.revision,a.name,a.captured_at,a.modified_at,a.is_favorite,a.latitude,
        a.longitude,a.inventory_complete,a.is_offline,a.deletion_blockers,a.apple_visibility,
        r.native_id,r.name,r.role,hex(r.sha1),r.bytes)
        FROM asset a LEFT JOIN asset_resource r ON r.asset_pk=a.pk ORDER BY a.native_id,r.ordinal
        """)
        journal = try db.rows("SELECT body FROM journal ORDER BY family,ordinal")
            + db.rows("SELECT body FROM receipt ORDER BY id")
            + db.rows("SELECT body FROM kv ORDER BY key")
            + db.rows("SELECT body FROM connection ORDER BY kind,id")
    }
}

extension RustRuntime {
    func fixtureMembership(_ candidates: Set<AssetKey>) async throws -> (gallery: [String], readable: [AssetKey]) {
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        var gallery: [String] = []
        var readable: [AssetKey] = []
        for key in candidates {
            if try await query.viewerAnchor(.init(grouping: .all, key: key, spec: spec)).cursor != nil {
                gallery.append(key.assetID)
            }
            do {
                _ = try ordinaryContentRevision(keys: [key], expectedRevision: nil, requiresPublishedKey: true)
                readable.append(key)
            } catch is CancellationError {}
        }
        return (gallery.sorted(), readable)
    }
}
