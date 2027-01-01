import Foundation
import SQLite3
import SuwopShell

struct FixtureProtection: Codable {
    let id: String
    let key: AssetKey
}

struct FixtureCatalog {
    let root: URL
    let appleScope: String

    static func directory() -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    }

    init(
        root: URL,
        appleScope: String,
        connection: ConnectionSettings? = nil,
        immichConnections: [ImmichConnection] = [],
        protectedEntries: [FixtureProtection] = []
    ) throws {
        self.root = root
        self.appleScope = appleScope
        try execute("INSERT OR IGNORE INTO kv(key,body) VALUES('apple.scope',\(json(appleScope)))")
        if let connection, let server = immichConnections.first {
            try execute("""
            INSERT INTO connection VALUES(0,\(quote(server.scope)),0,\(json(server)));
            INSERT INTO connection VALUES(3,'',1,\(json(connection)));
            INSERT OR IGNORE INTO kv(key,body) VALUES('connection.revision','null');
            """)
        }
        try execute("""
        CREATE TABLE IF NOT EXISTS fixture_writes (n INTEGER);
        INSERT INTO fixture_writes SELECT 0 WHERE NOT EXISTS(SELECT 1 FROM fixture_writes);
        CREATE TRIGGER IF NOT EXISTS fixture_insert AFTER INSERT ON journal BEGIN UPDATE fixture_writes SET n=n+1; END;
        CREATE TRIGGER IF NOT EXISTS fixture_update AFTER UPDATE ON journal BEGIN UPDATE fixture_writes SET n=n+1; END;
        CREATE TRIGGER IF NOT EXISTS fixture_delete AFTER DELETE ON journal BEGIN UPDATE fixture_writes SET n=n+1; END;
        """)
        for entry in protectedEntries {
            try insert(entry, id: entry.id, family: 7)
            try fence(entry.key, kind: 0, owner: "j7:" + entry.id)
        }
    }

    func fence(_ key: AssetKey, kind: Int, owner: String) throws {
        try execute("""
        INSERT INTO fence(provider,scope,native_id,kind,owner,session,satisfied) VALUES(
        \(key.provider == .apple ? 0 : 1),\(quote(key.scope)),\(quote(key.assetID)),\(kind),\(quote(owner)),0,0)
        """)
    }

    func insert(_ row: some Encodable, id: String, family: Int) throws {
        try execute("""
        INSERT INTO journal(family,id,ordinal,phase,attempt_id,body)
        VALUES(\(family),\(quote(id)),(SELECT coalesce(max(ordinal),0)+1 FROM journal WHERE family=\(family)),
        0,randomblob(16),\(json(row)))
        """)
    }

    func put(_ value: some Encodable, key: String) throws {
        try execute("INSERT OR REPLACE INTO kv(key,body) VALUES(\(quote(key)),\(json(value)))")
    }

    var writes: Int {
        do {
            return try database { db in
                var statement: OpaquePointer?
                defer { sqlite3_finalize(statement) }
                guard sqlite3_prepare_v2(db, "SELECT n FROM fixture_writes", -1, &statement, nil) == SQLITE_OK,
                      sqlite3_step(statement) == SQLITE_ROW else { throw CancellationError() }
                return Int(sqlite3_column_int64(statement, 0))
            }
        } catch { preconditionFailure("Missing fixture write count") }
    }

    var immichVisibilityOperations: [ImmichVisibilityOperation] {
        rows(6)
    }

    var protectedEntries: [FixtureProtection] {
        rows(7)
    }

    var connection: ConnectionSettings? {
        try? strings("SELECT body FROM connection WHERE kind=3 LIMIT 1").first.map {
            try Wire.decoder().decode(ConnectionSettings.self, from: Data($0.utf8))
        }
    }

    func contents() throws -> [String] {
        try strings("""
        SELECT body FROM journal ORDER BY family,ordinal LIMIT 100
        """) + strings("SELECT body FROM connection ORDER BY kind,id LIMIT 63")
            + strings("SELECT body FROM kv WHERE key NOT LIKE 'vrt.%' ORDER BY key LIMIT 100")
            + strings("SELECT native_id||revision||eligible FROM asset ORDER BY pk LIMIT 512")
    }

    func recoveredContents() throws -> [String] {
        let copy = Self.directory()
        try FileManager.default.createDirectory(at: copy, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: copy) }
        try execute("VACUUM INTO \(quote(copy.appendingPathComponent("catalog.sqlite3").path))")
        _ = try CoreBridge(root: copy)
        return try FixtureCatalog(root: copy, appleScope: appleScope).contents()
    }

    var unsettledAttempts: Int {
        (try? strings("SELECT rev FROM kv WHERE key='vrt.visibility.unsettled'").first.flatMap(Int.init)) ?? 0
    }

    private func strings(_ sql: String) throws -> [String] {
        try database { db in
            var statement: OpaquePointer?
            defer { sqlite3_finalize(statement) }
            guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else { throw CancellationError() }
            var values: [String] = []
            while true {
                switch sqlite3_step(statement) {
                case SQLITE_ROW: values.append(String(cString: sqlite3_column_text(statement, 0)))
                case SQLITE_DONE: return values
                default: throw CancellationError()
                }
            }
        }
    }

    func rows<T: Decodable>(_ family: Int) -> [T] {
        do {
            return try database { db in
                var statement: OpaquePointer?
                defer { sqlite3_finalize(statement) }
                let sql = "SELECT body FROM journal WHERE family=\(family) ORDER BY ordinal DESC LIMIT 100"
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else { throw CancellationError() }
                var result: [T] = []
                while sqlite3_step(statement) == SQLITE_ROW {
                    let body = String(cString: sqlite3_column_text(statement, 0))
                    try result.append(Wire.decoder().decode(T.self, from: Data(body.utf8)))
                }
                return result.reversed()
            }
        } catch { preconditionFailure("Fixture journal read failed") }
    }

    private func quote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "''") + "'"
    }

    func trash(_ item: TrashItem) throws {
        try execute("""
        INSERT INTO scope(bit,provider,name,access) VALUES(0,1,\(quote(item.identity.key.scope)),0);
        INSERT INTO trash_item VALUES(last_insert_rowid(),\(quote(item.identity.key.assetID)),0,\(json(item)));
        """)
    }

    private func json(_ value: some Encodable) throws -> String {
        guard let text = try String(data: Wire.encoder().encode(value), encoding: .utf8)
        else { throw CancellationError() }
        return quote(text)
    }

    private func database<T>(_ body: (OpaquePointer) throws -> T) throws -> T {
        var db: OpaquePointer?
        defer { sqlite3_close(db) }
        guard sqlite3_open_v2(root.appendingPathComponent("catalog.sqlite3").path, &db, SQLITE_OPEN_READWRITE, nil) ==
            SQLITE_OK,
            let db else { throw SuwopError("Fixture catalog unavailable") }
        sqlite3_busy_timeout(db, 5000)
        return try body(db)
    }

    func execute(_ sql: String) throws {
        try database { db in
            guard sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK else { throw SuwopError("Fixture seed failed") }
        }
    }
}
