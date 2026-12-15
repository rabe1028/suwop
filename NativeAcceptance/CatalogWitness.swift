import Foundation
import SQLite3
import SuwopShell

struct CatalogWitness {
    let root: URL

    func rows(_ sql: String) throws -> [String] {
        var database: OpaquePointer?
        var statement: OpaquePointer?
        defer {
            sqlite3_finalize(statement)
            sqlite3_close(database)
        }
        guard sqlite3_open_v2(
            root.appendingPathComponent("catalog.sqlite3").path,
            &database,
            SQLITE_OPEN_READONLY,
            nil
        ) == SQLITE_OK,
            sqlite3_prepare_v2(database, sql, -1, &statement, nil) == SQLITE_OK
        else {
            throw SuwopError("Fixture catalog unavailable")
        }
        var result: [String] = []
        while true {
            switch sqlite3_step(statement) {
            case SQLITE_ROW:
                guard result.count < 256, let text = sqlite3_column_text(statement, 0) else {
                    throw SuwopError("Unexpected fixture inventory")
                }
                result.append(String(cString: text))
            case SQLITE_DONE: return result
            default: throw SuwopError("Fixture catalog read failed")
            }
        }
    }

    func first<T: Decodable>(_ sql: String, as _: T.Type) throws -> T? {
        try rows(sql).first.map { try Wire.decoder().decode(T.self, from: Data($0.utf8)) }
    }
}
