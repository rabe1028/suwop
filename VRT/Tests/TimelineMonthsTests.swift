import SuwopShell
@testable import SuwopVRTHost
import XCTest

private actor CountedReading: WindowReading {
    let query: LibraryQuery
    private(set) var monthReads = 0

    init(_ query: LibraryQuery) {
        self.query = query
    }

    func sections(_ request: DateSections) async throws -> SectionPage {
        monthReads += request.grouping == .months ? 1 : 0
        return try await query.sections(request)
    }

    func sectionHint(_ request: PositionOf) async throws -> SectionHint {
        try await query.sectionHint(request)
    }

    func position(_ request: PositionOf) async throws -> PhotoPosition {
        try await query.position(request)
    }

    func layout(_ request: GalleryLayout) async throws -> WindowLayout {
        try await query.layout(request)
    }

    func page(_ request: GalleryPage) async throws -> TilePage {
        try await query.page(request)
    }

    func tiles(_ request: PhotoTiles) async throws -> TilePage {
        try await query.tiles(request)
    }

    func delta(_ request: WindowDelta) async throws -> WindowDeltaReply {
        try await query.delta(request)
    }
}

@MainActor final class TimelineMonthsTests: XCTestCase {
    func testMonthsAreReadOnceForEachStateOfTheLibrary() async throws {
        let library = try await DatedLibrary(Array(0 ..< 100))
        let source = try CountedReading(library.query)
        let window = PhotoWindow(query: source, request: .init(
            grouping: .all, spec: BrowserOptions(filter: .all, query: "", sort: .newest)
        ))
        await window.reload()
        let months = TimelineMonths()
        await months.load(window)
        let shown = months.months
        XCTAssertGreaterThan(shown.count, 2)
        await months.load(window)
        var reads = await source.monthReads
        XCTAssertEqual(reads, 1)

        try await library.contain(Array(0 ..< 200))
        let seq = try await library.query.layout(.init(grouping: .all, spec: window.spec)).seq
        await window.refresh(sinceLayoutBelow: seq)
        await months.load(window)
        reads = await source.monthReads
        XCTAssertEqual(reads, 2)
        XCTAssertGreaterThan(months.months.count, shown.count)
    }
}
