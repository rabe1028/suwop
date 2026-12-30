import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class RowPagesTests: XCTestCase {
    private var source = Array(0 ..< 25)

    func testRowsContinueUntilThereAreNoMore() async throws {
        let pages = RowPages<Int>(size: 10)
        try await pages.reload(read)
        XCTAssertEqual(pages.rows, Array(0 ..< 10))
        XCTAssertTrue(pages.hasMore)
        try await pages.readMore(read)
        try await pages.readMore(read)
        XCTAssertEqual(pages.rows, source)
        XCTAssertFalse(pages.hasMore)
        try await pages.readMore { _, _ in
            XCTFail("The list is complete")
            return []
        }
    }

    func testReloadKeepsTheRowsAlreadyScrolledTo() async throws {
        let pages = RowPages<Int>(size: 10)
        try await pages.reload(read)
        try await pages.readMore(read)
        source.removeFirst()
        try await pages.reload(read)
        XCTAssertEqual(pages.rows, Array(1 ..< 21))
        XCTAssertTrue(pages.hasMore)
    }

    func testRowsThatCouldNotBeReadAreAskedForAgain() async throws {
        let pages = RowPages<Int>(size: 10)
        try await pages.reload(read)
        await assertFails { try await pages.readMore { _, _ in throw SuwopError("Unreadable") } }
        XCTAssertTrue(pages.stopped)
        pages.resume()
        XCTAssertFalse(pages.stopped)
        await assertFails { try await pages.reload { _, _ in throw SuwopError("Unreadable") } }
        XCTAssertTrue(pages.stopped)
        try await pages.readMore(read)
        XCTAssertFalse(pages.stopped)
        XCTAssertEqual(pages.rows, Array(0 ..< 20))
    }

    func testAListWithoutRowsHasNothingToContinue() async {
        let pages = RowPages<Int>(size: 10)
        await assertFails { try await pages.reload { _, _ in throw SuwopError("Unreadable") } }
        XCTAssertFalse(pages.stopped)
    }

    private func assertFails(_ read: () async throws -> Void) async {
        do {
            try await read()
            XCTFail("The rows cannot be read")
        } catch {
            XCTAssertEqual(error.userFacingMessage, "Unreadable")
        }
    }

    func testEmptySourceIsComplete() async throws {
        let pages = RowPages<Int>(size: 10)
        source = []
        try await pages.reload(read)
        XCTAssertEqual(pages.rows, [])
        XCTAssertFalse(pages.hasMore)
    }

    func testOnlyTheLastReloadCounts() async throws {
        let pages = RowPages<Int>(size: 10)
        try await pages.reload { _, _ in
            try await pages.reload { _, _ in [2] }
            return [1]
        }
        XCTAssertEqual(pages.rows, [2])
    }

    func testRowsOfAnEarlierStateAreNotAppended() async throws {
        let pages = RowPages<Int>(size: 10)
        try await pages.reload(read)
        try await pages.readMore { _, _ in
            pages.removeAll()
            return [99]
        }
        XCTAssertEqual(pages.rows, [])
        try await pages.reload { after, limit in
            try await pages.readMore { _, _ in
                XCTFail("The rows are being read again")
                return []
            }
            return self.read(after, limit)
        }
    }

    private func read(_ after: Int?, _ limit: Int64) -> [Int] {
        Array(source.drop { $0 <= after ?? -1 }.prefix(Int(limit)))
    }
}
