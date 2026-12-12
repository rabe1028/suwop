import Foundation
@testable import SuwopShell
import Testing

private actor WindowSource: WindowReading {
    private(set) var reads: Int64 = 0
    private var stale: Bool
    init(stale: Bool) {
        self.stale = stale
    }

    func layout(_: GalleryLayout) -> WindowLayout {
        reads += 1
        return WindowLayout(
            counts: LibraryCounts(favorites: 0, live: 0, raw: 0, total: 100_000, videos: 0),
            sections: 1,
            seq: reads,
            total: 100_000
        )
    }

    func sections(_: DateSections) -> SectionPage {
        let anchors = (1 ... 24).map { Cursor(id: Int64($0) * 4096) }
        return SectionPage(
            sections: [DateSection(anchors: anchors, count: 100_000, start: Cursor(id: 0))], seq: reads
        )
    }

    func page(_ input: GalleryPage) -> TilePage {
        let seq = stale ? 0 : reads
        stale = false
        let tiles = (0 ..< input.limit).map { index in
            let id = input.anchor.id + input.skip + index
            let key = AssetKey(provider: .apple, scope: "apple", assetID: String(id))
            return PhotoTile(
                badges: 0,
                cursor: Cursor(id: id),
                id: id,
                memberCount: 1,
                presence: .appleOnly,
                preview: PreviewRef(cacheId: String(id), key: key, revision: String(seq)),
                selected: false
            )
        }
        return TilePage(seq: seq, tiles: tiles)
    }

    func delta(_ input: WindowDelta) -> WindowDeltaReply {
        switch input.spec.query {
        case "layout": .layout(.init(seq: 2))
        case "rows": .rows(.init(seq: 2))
        default: .unchanged(.init(seq: 2))
        }
    }
}

@MainActor struct PhotoWindowTests {
    private func loaded(_ window: PhotoWindow, row: Int) async throws -> PhotoTile {
        for _ in 0 ..< 500 {
            if let tile = window.tile(row: row, column: 0) {
                return tile
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        throw SuwopError("Missing tile")
    }

    @Test func registryRoutesEachDeltaToItsWindow() async throws {
        let registry = WindowRegistry()
        let windows = ["unchanged", "rows", "layout"].map { text in
            PhotoWindow(query: WindowSource(stale: false), request: .init(
                grouping: .all, spec: .init(filter: .all, query: text, sort: .newest)
            ))
        }
        for window in windows {
            registry.register(window)
            await window.reload()
            _ = try await loaded(window, row: 1)
        }
        registry.changed(2)
        for _ in 0 ..< 500 {
            if windows.allSatisfy({ $0.layout?.seq == 2 }) {
                break
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(windows.map { $0.layout?.seq } == [2, 2, 2])
        #expect(windows.map(\.rowsApplied) == [0, 1, 0])
        let first = try await loaded(windows[0], row: 1)
        let refreshed = try await loaded(windows[2], row: 1)
        #expect(first.preview.revision == "1")
        #expect(refreshed.preview.revision == "2")
    }

    @Test func distantScrollKeepsAtMostSixteenPages() async throws {
        let window = PhotoWindow(
            query: WindowSource(stale: false),
            request: GalleryLayout(grouping: .all, spec: BrowserOptions(filter: .all, query: "", sort: .newest))
        )
        await window.reload()
        for index in 0 ..< 25 {
            let row = index * 256 + 1
            window.show([row])
            let tile = try await loaded(window, row: row)
            #expect(tile.id == Int64(index * 1024))
            #expect(window.pages.count <= 16)
            #expect(window.pages.values.allSatisfy { $0.count <= 256 })
        }
        #expect(window.tile(row: 1, column: 0) == nil)
    }

    @Test func stalePageRequiresAnotherLayoutBeforeDisplay() async throws {
        let query = WindowSource(stale: true)
        let window = PhotoWindow(
            query: query, request: GalleryLayout(
                grouping: .all,
                spec: BrowserOptions(filter: .all, query: "", sort: .newest)
            )
        )
        await window.reload()
        let tile = try await loaded(window, row: 1)
        #expect(tile.preview.revision == "2")
        #expect(await query.reads == 2)
    }
}
