import Foundation
import SQLite3
@testable import SuwopShell

func testCatalogRoot() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
}

extension LibraryQuery {
    func gallery(_ text: String = "") async throws -> [PhotoTile] {
        let spec = BrowserOptions(filter: .all, query: text, sort: .newest)
        let sections = try await sections(.init(grouping: .all, limit: 1, spec: spec))
        guard let anchor = sections.sections.first?.start else { return [] }
        return try await page(.init(anchor: anchor, grouping: .all, limit: 100, skip: 0, spec: spec)).tiles
    }

    func appleVisibility() async throws -> [AppleVisibilityOperation] {
        try await journalPage(.init(family: .appleVisibility, limit: 100)).map {
            guard case let .appleVisibility(row) = $0.record else { throw SuwopError("Expected Apple visibility") }
            return row
        }
    }

    func appleTrash() async throws -> [AppleTrashOperation] {
        try await journalPage(.init(family: .appleTrash, limit: 100)).map {
            guard case let .appleTrash(row) = $0.record else { throw SuwopError("Expected Apple trash") }
            return row
        }
    }
}

func executeFixtureSQL(_ root: URL, _ sql: String) throws {
    var database: OpaquePointer?
    defer { sqlite3_close(database) }
    let path = root.appendingPathComponent("catalog.sqlite3").path
    guard sqlite3_open_v2(path, &database, SQLITE_OPEN_READWRITE, nil) == SQLITE_OK,
          sqlite3_exec(database, sql, nil, nil, nil) == SQLITE_OK
    else { throw SuwopError("Could not prepare catalog fixture") }
}

extension LibraryQuery {
    func visibilityRecords() throws -> [ImmichVisibilityOperation] {
        let entries: [JournalEntry] = try readNow(15, JournalPage(family: .immichVisibility, limit: 100))
        return try entries.map {
            guard case let .immichVisibility(row) = $0.record else { throw SuwopError("Expected visibility") }
            return row
        }
    }

    func ordinaryAsset(_ key: AssetKey) throws -> StoredAsset? {
        try assetReply(key).asset
    }

    func assetReply(_ key: AssetKey) throws -> AssetReply {
        try readNow(23, AssetRecord(key: key))
    }
}

extension LibraryQuery {
    func singleDetail() throws -> PhotoInfo {
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let page: SectionPage = try readNow(2, DateSections(grouping: .all, limit: 1, spec: spec))
        guard let section = page.sections.first, section.count == 1 else { throw SuwopError("Expected one photo") }
        return try readNow(7, PhotoDetail(id: section.start.id))
    }

    func hasReceipts() throws -> Bool {
        let rows: [ReceiptSummary] = try readNow(13, Receipts(limit: 1))
        return !rows.isEmpty
    }
}
