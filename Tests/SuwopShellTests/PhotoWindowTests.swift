import Foundation
@testable import SuwopShell
import Testing

private actor WindowSource: WindowReading {
    private(set) var reads: Int64 = 0
    private(set) var pageStarts: [Int64] = []
    private(set) var anchorReads = 0
    private(set) var delayedAnchors: CheckedContinuation<Void, Never>?
    private var holdPage = false
    private var heldPage: CheckedContinuation<Void, Never>?
    private(set) var delayedRows: CheckedContinuation<Void, Never>?
    private(set) var delayedLayout: CheckedContinuation<Void, Never>?
    private var stale: Bool
    init(stale: Bool) {
        self.stale = stale
    }

    func resumeRows() {
        delayedRows?.resume()
        delayedRows = nil
    }

    func resumeLayout() {
        delayedLayout?.resume()
        delayedLayout = nil
    }

    func layout(_ request: GalleryLayout) async -> WindowLayout {
        reads += 1
        if request.spec.query == "race", reads == 2 {
            await withCheckedContinuation { delayedLayout = $0 }
        }
        return WindowLayout(
            counts: LibraryCounts(favorites: 0, live: 0, raw: 0, total: 100_000, videos: 0),
            sections: 1,
            seq: reads,
            total: 100_000
        )
    }

    func sectionHint(_: PositionOf) -> SectionHint {
        SectionHint(key: 2, seq: reads)
    }

    func position(_ lookup: PositionOf) throws -> PhotoPosition {
        if lookup.grouping == .days {
            guard lookup.anchors.first?.id == 10 else { throw SuwopError("Wrong section") }
            return PhotoPosition(index: 1, section: 2, seq: reads)
        }
        guard lookup.anchors.last?.id == 98304, lookup.anchors.count == 25 else {
            throw SuwopError("Missing anchors")
        }
        return PhotoPosition(index: 99999, seq: reads)
    }

    func openingSections(_ request: DateSections) async -> SectionPage {
        guard request.spec.query.hasPrefix("defer") else { return await sections(request) }
        return SectionPage(sections: [DateSection(count: 100_000, start: Cursor(id: 0))], seq: reads)
    }

    func resumeAnchors() {
        delayedAnchors?.resume()
        delayedAnchors = nil
    }

    func sections(_ request: DateSections) async -> SectionPage {
        anchorReads += 1
        let original = reads
        if request.spec.query == "deferRace", anchorReads == 1 {
            await withCheckedContinuation { delayedAnchors = $0 }
        }
        if request.grouping == .days {
            let first = request.after == nil
            let section = DateSection(count: 8, key: first ? 1 : 2, start: Cursor(id: first ? 1 : 10))
            return SectionPage(next: first ? Cursor(id: 8) : nil, sections: [section], seq: reads)
        }
        let anchors = (1 ... 24).map { Cursor(id: Int64($0) * 4096) }
        return SectionPage(
            sections: [DateSection(anchors: anchors, count: 100_000, start: Cursor(id: 0))], seq: original
        )
    }

    func holdFirstPage() {
        holdPage = true
    }

    func resumePage() {
        holdPage = false
        heldPage?.resume()
        heldPage = nil
    }

    func page(_ input: GalleryPage) async -> TilePage {
        pageStarts.append(input.anchor.id + input.skip)
        if holdPage, pageStarts.count == 1 {
            await withCheckedContinuation { heldPage = $0 }
        }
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

    func tiles(_: PhotoTiles) throws -> TilePage {
        throw SuwopError("Unreadable")
    }

    func delta(_ input: WindowDelta) async -> WindowDeltaReply {
        if input.spec.query == "race" {
            await withCheckedContinuation { delayedRows = $0 }
            return .rows(.init(seq: 2))
        }
        if input.spec.query == "badge" || input.spec.query == "raster" {
            let ref = PreviewRef(
                cacheId: input.spec.query == "raster" ? "new" : "0",
                key: AssetKey(provider: .apple, scope: "apple", assetID: "0"),
                revision: input.spec.query == "raster" ? "2" : "1"
            )
            let tile = PhotoTile(
                badges: 1,
                cursor: Cursor(id: 0),
                id: 0,
                memberCount: 1,
                presence: .appleOnly,
                preview: ref,
                selected: false
            )
            let counts = LibraryCounts(favorites: 1, live: 0, raw: 0, total: 100_000, videos: 0)
            return .rows(.init(counts: counts, seq: 2, tiles: [tile]))
        }
        return switch input.spec.query {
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

    @Test func viewerReturnUsesAnchorsAndLoadsMissingSections() async {
        for grouping in [Grouping.all, .days] {
            let window = PhotoWindow(
                query: WindowSource(stale: false),
                request: .init(grouping: grouping, spec: .init(filter: .all, query: "", sort: .newest)),
                preloadFirstRow: false
            )
            await window.reload()
            let row = await window.row(for: Cursor(id: grouping == .all ? 99999 : 11))
            #expect(row == (grouping == .all ? 25000 : 4))
        }
    }

    @Test func unmountedGalleryDoesNotRequestNativeImages() async throws {
        var precached = false
        let window = PhotoWindow(
            query: WindowSource(stale: false),
            request: .init(grouping: .all, spec: .init(filter: .all, query: "", sort: .newest)),
            preloadFirstRow: false,
            precache: { _, start in precached = start }
        )
        await window.reload()
        #expect(window.layout?.total == 100_000)
        #expect(window.visibleTile == nil)
        #expect(!precached)
        window.show([1])
        _ = try await loaded(window, row: 1)
        #expect(precached)
    }

    @Test func openingViewportSurvivesLayoutAndHandsItsPageToTheGrid() async throws {
        let source = WindowSource(stale: false)
        var starts = [String]()
        let window = PhotoWindow(
            query: source,
            request: .init(grouping: .all, spec: .init(filter: .all, query: "", sort: .newest)),
            preloadFirstRow: false,
            precache: { refs, start in
                if start {
                    starts.append(refs[0].cacheId)
                }
            }
        )
        window.show([1])
        await window.reload()
        let first = try await loaded(window, row: 1)
        #expect(window.visibleTile?.id == first.id)
        window.resize(6)
        window.show([1, 2, 3])
        #expect(window.visibleTile?.id == first.id)
        #expect(window.tile(row: 2, column: 1)?.id == 7)
        #expect(await source.reads == 1)
        #expect(await source.pageStarts.filter { $0 == 0 }.count == 1)
        #expect(starts.filter { $0 == "0" }.count == 1)
        window.close()
        #expect(window.visibleTile == nil)
    }

    @Test func thumbnailDemandFollowsVisibleRowsEvenWhenOldPagesStayCached() async throws {
        var active = Set<String>()
        var peak = 0
        let window = PhotoWindow(
            query: WindowSource(stale: false),
            request: .init(grouping: .all, spec: .init(filter: .all, query: "", sort: .newest)),
            preloadFirstRow: false,
            precache: { refs, start in
                let ids = refs.map(\.cacheId)
                if start {
                    active.formUnion(ids)
                    peak = max(peak, active.count)
                } else {
                    active.subtract(ids)
                }
            }
        )
        await window.reload()
        window.show([64, 65])
        _ = try await loaded(window, row: 64)
        _ = try await loaded(window, row: 65)
        #expect(active.isSuperset(of: ["252", "256"]))
        window.show([1025])
        _ = try await loaded(window, row: 1025)
        #expect(active.contains("4096"))
        #expect(!active.contains("252"))
        #expect(window.tile(row: 64, column: 0) != nil)
        #expect(peak <= 64)
        window.show([])
        #expect(active.isEmpty)
        window.show([1025])
        #expect(active.contains("4096"))
        window.close()
        #expect(active.isEmpty)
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

    @Test(arguments: ["badge", "raster"])
    func rowsUpdateOnlyChangedPreviews(_ operation: String) async throws {
        let source = WindowSource(stale: false)
        var starts: [String] = []
        var stops: [String] = []
        let window = PhotoWindow(
            query: source,
            request: .init(grouping: .all, spec: .init(filter: .all, query: operation, sort: .newest)),
            precache: { refs, start in
                if let first = refs.first {
                    if start {
                        starts.append(first.cacheId)
                    } else {
                        stops.append(first.cacheId)
                    }
                }
            }
        )
        await window.reload()
        _ = try await loaded(window, row: 1)
        _ = try await loaded(window, row: 65)
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.visibleTile?.badges == 1)
        #expect(window.layout?.counts.favorites == 1)
        #expect(window.tile(row: 65, column: 0)?.id == 256)
        #expect(await source.pageStarts == [0, 256])
        #expect(starts == (operation == "raster" ? ["0", "new"] : ["0"]))
        #expect(stops == (operation == "raster" ? ["0"] : []))
    }

    @Test func timelineResizeReflowsExistingPagesWithoutReloadingTheCatalog() async throws {
        let source = WindowSource(stale: false)
        let window = PhotoWindow(
            query: source,
            request: .init(grouping: .all, spec: .init(filter: .all, query: "defer", sort: .newest))
        )
        await window.reload()
        _ = try await loaded(window, row: 1)
        window.resize(6)
        #expect(window.rowCount == 16668)
        #expect(window.tile(row: 2, column: 1)?.id == 7)
        window.show([16667])
        let last = try await loaded(window, row: 16667)
        #expect(last.id == 99996)
        #expect(window.tile(row: 16667, column: 3)?.id == 99999)
        #expect(window.tile(row: 16667, column: 4) == nil)
        #expect(await source.reads == 1)
        #expect(await source.anchorReads == 1)
    }

    @Test func forwardSwipesReuseResidentCursorsAcrossSeekBoundaries() async throws {
        let source = WindowSource(stale: false)
        let window = PhotoWindow(
            query: source,
            request: .init(grouping: .all, spec: .init(filter: .all, query: "defer", sort: .newest))
        )
        await window.reload()
        // Walk past two boundaries, including jumps over the prefetched page.
        for offset in stride(from: 0, through: 9216, by: 512) {
            let row = 1 + offset / window.width
            window.show([row])
            let tile = try await loaded(window, row: row)
            #expect(tile.id == Int64(offset))
        }
        #expect(await source.anchorReads == 0)
        window.show([24001])
        let far = try await loaded(window, row: 24001)
        #expect(far.id == 96000)
        #expect(await source.anchorReads == 1)
    }

    @Test func firstPageDefersAnchorsUntilDistantScrollOrViewerReturn() async throws {
        for scroll in [false, true] {
            let source = WindowSource(stale: false)
            let window = PhotoWindow(
                query: source,
                request: .init(grouping: .all, spec: .init(filter: .all, query: "defer", sort: .newest))
            )
            await window.reload()
            _ = try await loaded(window, row: 1)
            #expect(window.rowCount == 25001)
            #expect(await source.anchorReads == 0)
            if scroll {
                window.show([1025])
                let tile = try await loaded(window, row: 1025)
                #expect(tile.id == 4096)
            }
            #expect(await window.row(for: Cursor(id: 99999)) == 25000)
            #expect(await source.anchorReads == 1)
        }
    }

    @Test(arguments: [true, false])
    func anchorsRespectConcurrentResizeOrReload(_ resize: Bool) async throws {
        let source = WindowSource(stale: false)
        let window = PhotoWindow(
            query: source,
            request: .init(grouping: .all, spec: .init(filter: .all, query: "deferRace", sort: .newest))
        )
        await window.reload()
        let pending = Task { await window.row(for: Cursor(id: 99999)) }
        for _ in 0 ..< 500 {
            if await source.delayedAnchors != nil {
                break
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        try #require(await source.delayedAnchors != nil)
        if resize {
            window.resize(6)
        } else {
            await window.reload()
        }
        await source.resumeAnchors()
        if resize {
            #expect(await pending.value == 16667)
            #expect(window.rowCount == 16668)
            #expect(await source.reads == 1)
        } else {
            #expect(await pending.value == nil)
            #expect(window.layout?.seq == 2)
            #expect(window.bands.first?.section.anchors.isEmpty == true)
            #expect(await window.row(for: Cursor(id: 99999)) == 25000)
        }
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

    @Test func scrollingReplacesSpeculativeDemandWhileTheVisiblePageIsPending() async throws {
        let query = WindowSource(stale: false)
        await query.holdFirstPage()
        let window = PhotoWindow(
            query: query,
            request: .init(grouping: .all, spec: .init(filter: .all, query: "", sort: .newest))
        )
        await window.reload()
        for _ in 0 ..< 500 {
            if await !query.pageStarts.isEmpty {
                break
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        window.show([2001])
        await query.resumePage()
        let tile = try await loaded(window, row: 2001)
        #expect(tile.id == 8000)
        #expect(await query.pageStarts.prefix(2) == [0, 7936])
        #expect(window.tile(row: 1, column: 0) == nil)
    }

    @Test func firstViewportSurvivesRowsArrivingDuringResize() async throws {
        let source = WindowSource(stale: false)
        let window = PhotoWindow(
            query: source,
            request: .init(grouping: .all, spec: .init(filter: .all, query: "race", sort: .newest)),
            preloadFirstRow: false
        )
        await window.reload()
        let update = Task { await window.refresh(sinceLayoutBelow: 2) }
        for _ in 0 ..< 500 {
            if await source.delayedRows != nil {
                break
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        try #require(await source.delayedRows != nil)
        window.resize(3)
        for _ in 0 ..< 500 {
            if await source.delayedLayout != nil {
                break
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        try #require(await source.delayedLayout != nil)
        window.show([1])
        await source.resumeRows()
        await update.value
        await source.resumeLayout()
        let tile = try await loaded(window, row: 1)
        #expect(tile.preview.revision == "2")
        #expect(window.layout?.seq == 2)
        #expect(window.bands.first?.end == 33335)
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
