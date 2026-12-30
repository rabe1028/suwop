@testable import SuwopShell
import Testing

private actor UnreliableSource: WindowReading {
    enum Read {
        case layout, page, delta, laterSections
    }

    private var failing: Set<Read>
    private var seq: Int64 = 1

    init(failing: Set<Read>) {
        self.failing = failing
    }

    func change(failing: Set<Read> = []) {
        self.failing = failing
        seq += 1
    }

    private func answer(_ read: Read) throws {
        if failing.contains(read) {
            throw SuwopError("Unreadable")
        }
    }

    func layout(_: GalleryLayout) throws -> WindowLayout {
        try answer(.layout)
        return WindowLayout(
            counts: LibraryCounts(favorites: 0, live: 0, raw: 0, total: 8, videos: 0), sections: 1, seq: seq, total: 8
        )
    }

    func openingSections(_ request: DateSections) throws -> SectionPage {
        try sections(request)
    }

    func sections(_ request: DateSections) throws -> SectionPage {
        guard request.grouping == .days else {
            return SectionPage(sections: [DateSection(count: 8, start: Cursor(id: 0))], seq: seq)
        }
        let first = request.after.map { $0.id + 1 } ?? 0
        if first > 0 {
            try answer(.laterSections)
        }
        let sections = (first ..< min(40, first + request.limit)).map {
            DateSection(count: 1, key: $0, start: Cursor(id: $0))
        }
        return SectionPage(next: first + request.limit < 40 ? sections.last?.start : nil, sections: sections, seq: seq)
    }

    func sectionHint(_: PositionOf) -> SectionHint {
        SectionHint(seq: seq)
    }

    func position(_: PositionOf) -> PhotoPosition {
        PhotoPosition(index: 0, seq: seq)
    }

    func page(_: GalleryPage) throws -> TilePage {
        try answer(.page)
        return TilePage(seq: seq, tiles: (0 ..< 8).map { id in
            PhotoTile(
                badges: 0,
                cursor: Cursor(id: id),
                id: id,
                memberCount: 1,
                presence: .appleOnly,
                preview: PreviewRef(
                    cacheId: String(id),
                    key: AssetKey(provider: .apple, scope: "apple", assetID: String(id)),
                    revision: "1"
                ),
                selected: false
            )
        })
    }

    func tiles(_: PhotoTiles) throws -> TilePage {
        throw SuwopError("Unreadable")
    }

    func delta(_: WindowDelta) throws -> WindowDeltaReply {
        try answer(.delta)
        return .unchanged(.init(seq: seq))
    }
}

@MainActor struct PhotoWindowFailureTests {
    private func window(_ source: UnreliableSource, grouping: Grouping = .all) -> PhotoWindow {
        PhotoWindow(query: source, request: .init(
            grouping: grouping, spec: .init(filter: .all, query: "", sort: .newest)
        ))
    }

    private func eventually(_ condition: () -> Bool) async throws {
        for _ in 0 ..< 500 where !condition() {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(condition())
    }

    @Test func aLibraryThatCouldNotBeReadAppearsWithTheNextChange() async throws {
        let source = UnreliableSource(failing: [.layout])
        let window = window(source)
        await window.reload()
        #expect(window.failure == "Unreadable")
        await source.change()
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.failure == nil)
        #expect(window.layout?.total == 8)
        try await eventually { window.tile(row: 1, column: 0) != nil }
    }

    @Test func aFailedUpdateIsForgottenAfterTheNextOne() async throws {
        let source = UnreliableSource(failing: [])
        let window = window(source)
        await window.reload()
        try await eventually { window.tile(row: 1, column: 0) != nil }
        await source.change(failing: [.delta])
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.failure == "Unreadable")
        #expect(window.tile(row: 1, column: 0) != nil)
        await source.change()
        await window.refresh(sinceLayoutBelow: 3)
        #expect(window.failure == nil)
        #expect(window.layout?.seq == 3)
    }

    @Test func daysThatCouldNotBeReadAreAskedForAgain() async throws {
        let source = UnreliableSource(failing: [.laterSections])
        let window = window(source, grouping: .days)
        await window.reload()
        window.show([0, 1])
        try await eventually { window.failure != nil }
        #expect(window.bands.count == 16)
        await source.change()
        await window.refresh(sinceLayoutBelow: 2)
        try await eventually { window.bands.count == 40 }
        #expect(window.failure == nil)
    }

    @Test func photosThatCouldNotBeReadAreAskedForAgain() async throws {
        let source = UnreliableSource(failing: [.page])
        let window = window(source)
        await window.reload()
        try await eventually { window.failure != nil }
        #expect(window.tile(row: 1, column: 0) == nil)
        await source.change()
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.failure == nil)
        try await eventually { window.tile(row: 1, column: 0) != nil }
    }
}
