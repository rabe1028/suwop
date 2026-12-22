#if os(macOS)
    import Foundation
    import SQLite3
    @testable import SuwopShell
    import Testing

    @Test func hintChecksumMatchesTheTransferReaderAcrossChunkBoundaries() async throws {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: file) }
        let input = Data(repeating: 0xA5, count: 2 << 20) + Data([0x01, 0xFF])
        try input.write(to: file)
        let expected = try FileHashRequest().read(file)
        let result = try await FileHashRequest.hintChecksum(file)
        #expect(result.bytes == Int64(input.count))
        #expect(result.sha1 == expected.sha1)
        try Data().write(to: file)
        #expect(try await FileHashRequest.hintChecksum(file).bytes == 0)
    }

    @Test func cancelledHintChecksumStopsBeforeOpeningTheFile() async {
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await FileHashRequest.hintChecksum(URL(fileURLWithPath: "/missing"))
        }
        await #expect(throws: CancellationError.self) { try await task.value }
    }

    @Test func hintLookupStartsFromTheAssetIndex() throws {
        var handle: OpaquePointer?
        try #require(sqlite3_open(":memory:", &handle) == SQLITE_OK)
        defer { sqlite3_close(handle) }
        let schema = """
        CREATE TABLE ZASSET(Z_PK INTEGER PRIMARY KEY,ZUUID TEXT);
        CREATE TABLE ZINTERNALRESOURCE(ZASSET INTEGER,ZVERSION INTEGER,ZDATASTORECLASSID INTEGER,
            ZRESOURCETYPE INTEGER,ZDATASTORESUBTYPE INTEGER,ZDATALENGTH,ZFINGERPRINT);
        CREATE INDEX by_uuid ON ZASSET(ZUUID);
        CREATE INDEX by_part ON ZINTERNALRESOURCE(ZASSET,ZRESOURCETYPE,ZVERSION);
        CREATE INDEX by_group ON ZINTERNALRESOURCE(ZDATASTORECLASSID,ZDATASTORESUBTYPE);
        """
        try #require(sqlite3_exec(handle, schema, nil, nil, nil) == SQLITE_OK)
        var statement: OpaquePointer?
        defer { sqlite3_finalize(statement) }
        let sql = "EXPLAIN QUERY PLAN " + MacOriginalHint.resourceQuery
        try #require(sqlite3_prepare_v2(handle, sql, -1, &statement, nil) == SQLITE_OK)
        try #require(sqlite3_step(statement) == SQLITE_ROW)
        let first = try #require(sqlite3_column_text(statement, 3))
        #expect(String(cString: first).contains("by_uuid"))
    }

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
