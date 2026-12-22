#if os(macOS)
    import Foundation
    import SQLite3
    import SuwopShell
    import Testing

    @Test func primaryAndAlternateFingerprintsAreSeparateAndBounded() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let database = root.appendingPathComponent("database")
        try FileManager.default.createDirectory(at: database, withIntermediateDirectories: true)
        var handle: OpaquePointer?
        try #require(sqlite3_open(database.appendingPathComponent("Photos.sqlite").path, &handle) == SQLITE_OK)
        defer { sqlite3_close(handle) }
        let uuid = UUID().uuidString
        let primary = String(repeating: "A", count: 28)
        let alternate = String(repeating: "B", count: 28)
        let sql = """
        CREATE TABLE ZASSET(Z_PK INTEGER PRIMARY KEY,ZUUID TEXT);
        CREATE TABLE ZINTERNALRESOURCE(ZASSET,ZVERSION,ZDATASTORECLASSID,ZRESOURCETYPE,ZDATASTORESUBTYPE,ZDATALENGTH,ZFINGERPRINT);
        INSERT INTO ZASSET VALUES(1,'\(uuid)');
        INSERT INTO ZINTERNALRESOURCE VALUES(1,0,0,0,1,100,'\(primary)'), (1,0,0,4,17,200,'\(alternate)'),
            (1,1,0,0,1,100,'\(alternate)');
        """
        try #require(sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK)
        func read(_ id: String, _ bytes: Int64) throws -> String? {
            try MacOriginalHint.lookup(library: root, assetID: uuid + "/L0/001", resource: id, bytes: bytes)
        }
        #expect(try read("0:1", 100) == primary)
        #expect(try read("1:4", 200) == alternate)
        #expect(try read("0:1", 200) == nil)
        #expect(try read("1:7", 200) == nil)
        #expect(throws: SuwopError.self) { try read("2:9", 100) }
        let duplicate = "INSERT INTO ZINTERNALRESOURCE VALUES(1,0,0,0,1,100,'\(alternate)')"
        try #require(sqlite3_exec(handle, duplicate, nil, nil, nil) == SQLITE_OK)
        #expect(throws: SuwopError.self) { try read("0:1", 100) }
    }
#endif
