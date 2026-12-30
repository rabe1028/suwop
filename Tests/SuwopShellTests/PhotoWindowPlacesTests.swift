import Foundation
@testable import SuwopShell
import Testing

private actor DatedPhotos: WindowReading {
    private let total: Int64
    private let perSection: Int64
    private var seq: Int64 = 1
    private var changesAfter: Int?
    private var reads = 0
    private var removed: Int64 = 0
    private var holding = false
    private var held: [CheckedContinuation<Void, Never>] = []

    var isHeld: Bool {
        !held.isEmpty
    }

    func removeFirstPhoto() {
        removed += 1
        seq += 1
    }

    func hold() {
        holding = true
    }

    func release() {
        holding = false
        held.forEach { $0.resume() }
        held = []
    }

    private func waitForRelease() async {
        if holding {
            await withCheckedContinuation { held.append($0) }
        }
    }

    init(total: Int64, perSection: Int64, changesAfter: Int? = nil) {
        self.total = total
        self.perSection = perSection
        self.changesAfter = changesAfter
    }

    private func read() {
        reads += 1
        if let changesAfter, reads > changesAfter {
            seq += 1
        }
    }

    func layout(_: GalleryLayout) -> WindowLayout {
        WindowLayout(
            counts: LibraryCounts(favorites: 0, live: 0, raw: 0, total: total, videos: 0),
            sections: (total + perSection - 1) / perSection,
            seq: seq,
            total: total
        )
    }

    func openingSections(_ request: DateSections) -> SectionPage {
        page(of: request)
    }

    func sections(_ request: DateSections) -> SectionPage {
        read()
        return page(of: request)
    }

    private func page(of request: DateSections) -> SectionPage {
        guard request.grouping != .all else {
            return SectionPage(sections: [DateSection(count: total, start: Cursor(id: 0))], seq: seq)
        }
        let first = request.after.map { ($0.id + 1) / perSection } ?? 0
        let end = min((total + perSection - 1) / perSection, first + min(request.limit, 10))
        let sections = (first ..< end).map { key in
            DateSection(
                count: min(perSection, total - key * perSection), key: key, start: Cursor(id: key * perSection)
            )
        }
        let last = end * perSection
        return SectionPage(next: last < total ? Cursor(id: last - 1) : nil, sections: sections, seq: seq)
    }

    func page(_ input: GalleryPage) async -> TilePage {
        await waitForRelease()
        read()
        let first = input.anchor.id + input.skip
        let end = input.section.map { min(total, ($0 + 1) * perSection) } ?? total
        return TilePage(seq: seq, tiles: (first ..< min(end, first + input.limit)).map { photo($0 + removed) })
    }

    func sectionHint(_ lookup: PositionOf) -> SectionHint {
        SectionHint(key: lookup.cursor.id / perSection, seq: seq)
    }

    func position(_ lookup: PositionOf) async -> PhotoPosition {
        await waitForRelease()
        return PhotoPosition(index: lookup.cursor.id % perSection, section: lookup.cursor.id / perSection, seq: seq)
    }

    func tiles(_ request: PhotoTiles) -> TilePage {
        TilePage(seq: seq, tiles: request.ids.filter { $0 >= removed }.map { photo($0) })
    }

    func delta(_: WindowDelta) -> WindowDeltaReply {
        .unchanged(.init(seq: seq))
    }
}

@MainActor struct PhotoWindowPlacesTests {
    private func window(_ photos: DatedPhotos, _ grouping: Grouping) async -> PhotoWindow {
        let window = PhotoWindow(
            query: photos,
            request: .init(grouping: grouping, spec: .init(filter: .all, query: "", sort: .newest)),
            preloadFirstRow: false
        )
        await window.reload()
        return window
    }

    private func arrival(at index: Int, in window: PhotoWindow) async throws -> PhotoTile {
        window.show(around: index)
        for _ in 0 ..< 500 {
            if let tile = window.tile(at: index) {
                return tile
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        throw SuwopError("Missing tile")
    }

    @Test(arguments: [0, 255, 256, 999])
    func photosAreFoundByPositionAtEveryWidth(index: Int) async throws {
        let window = await window(DatedPhotos(total: 1000, perSection: 1000), .all)
        #expect(try await arrival(at: index, in: window).id == Int64(index))
        window.resize(3)
        #expect(try await arrival(at: index, in: window).id == Int64(index))
        #expect(window.tile(at: -1) == nil)
        #expect(window.tile(at: 1000) == nil)
    }

    @Test(arguments: [Grouping.all, .days])
    func formerPhotosStayUntilTheirReplacementsAreRead(grouping: Grouping) async throws {
        let photos = DatedPhotos(total: 600, perSection: 600)
        let window = await window(photos, grouping)
        window.show([1])
        try await drawn(0, in: window)
        await photos.hold()
        await photos.removeFirstPhoto()
        await window.reload()
        #expect(window.tile(row: 1, column: 1) == nil)
        #expect(window.drawnTile(row: 1, column: 0) == nil)
        #expect(window.drawnTile(row: 1, column: 1)?.id == 1)
        await photos.release()
        try await drawn(1, in: window)
    }

    @Test func formerPhotosAreForgottenOnceReplacedOrClosed() async throws {
        let photos = DatedPhotos(total: 6000, perSection: 6000)
        let window = await window(photos, .all)
        window.show([1000])
        try await drawn(3996, row: 1000, in: window)
        window.show([1])
        try await drawn(0, in: window)
        await photos.removeFirstPhoto()
        await window.reload()
        try await drawn(1, in: window)
        for _ in 0 ..< 500 where window.drawnTile(row: 1000, column: 0) != nil {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(window.drawnTile(row: 1000, column: 0) == nil)
        await photos.hold()
        await window.reload()
        #expect(window.drawnTile(row: 1, column: 0) != nil)
        window.close()
        #expect(window.drawnTile(row: 1, column: 0) == nil)
        await photos.release()
    }

    private func drawn(_ id: Int64, row: Int = 1, in window: PhotoWindow) async throws {
        for _ in 0 ..< 500 where window.drawnTile(row: row, column: 0)?.id != id {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(window.drawnTile(row: row, column: 0)?.id == id)
    }

    @Test func daysKeepTheirPhotosWhenTheColumnsChange() async throws {
        let photos = DatedPhotos(total: 70, perSection: 7)
        let window = await window(photos, .days)
        window.show([1, 4])
        try await drawn(7, row: 4, in: window)
        await photos.hold()
        window.resize(3)
        #expect(window.bands.prefix(3).map(\.id) == [0, 4, 8])
        #expect(window.tile(row: 5, column: 0)?.id == 7)
        #expect(window.tile(row: 7, column: 0)?.id == 13)
        #expect(window.tile(row: 7, column: 1) == nil)
        await photos.release()
    }

    @Test func aRowIsFoundAlthoughTheColumnsChangeMeanwhile() async throws {
        let photos = DatedPhotos(total: 700, perSection: 7)
        let window = await window(photos, .days)
        await photos.hold()
        let row = Task { await window.row(for: Cursor(id: 350)) }
        for _ in 0 ..< 500 {
            if await photos.isHeld {
                break
            }
            try await Task.sleep(for: .milliseconds(2))
        }
        window.resize(3)
        await photos.release()
        #expect(await row.value == 50 * 4 + 1)
        #expect(window.band(at: 50 * 4 + 1)?.section.start.id == 350)
    }

    @Test func aRowInALaterCatalogWaitsForItsLayout() async {
        let photos = DatedPhotos(total: 70, perSection: 7)
        let window = await window(photos, .days)
        #expect(!window.isOutdated)
        await photos.removeFirstPhoto()
        #expect(await window.row(for: Cursor(id: 14)) == nil)
        #expect(window.isOutdated)
        await window.refresh(sinceLayoutBelow: 2)
        #expect(!window.isOutdated)
        #expect(await window.row(for: Cursor(id: 14)) == 7)
    }

    @Test func everyRowBelongsToItsSection() async {
        let window = await window(DatedPhotos(total: 100, perSection: 9), .days)
        for (row, section) in window.bands.flatMap({ band in (band.id ..< band.end).map { ($0, band.section.key) } }) {
            #expect(window.band(at: row)?.section.key == section)
        }
        #expect(window.band(at: -1) == nil)
        #expect(window.bands.last.flatMap { window.band(at: $0.end) } == nil)
    }

    @Test func positionsNeedAnUngroupedWindow() async {
        let window = await window(DatedPhotos(total: 40, perSection: 8), .days)
        window.show([1])
        #expect(window.tile(at: 0) == nil)
    }

    @Test func everyMonthIsListedAcrossPages() async throws {
        let window = await window(DatedPhotos(total: 250, perSection: 10), .all)
        let months = try await window.months()
        #expect(months?.map(\.start.id) == (0 ..< 25).map { $0 * 10 })
        #expect(months?.reduce(0) { $0 + $1.count } == 250)
    }

    @Test(arguments: [Grouping.months, .years])
    func everyCardIsKnownBeforeAndAfterAChange(grouping: Grouping) async {
        let photos = DatedPhotos(total: 28000, perSection: 700)
        let window = await window(photos, grouping)
        #expect(window.bands.count == 40)
        await photos.removeFirstPhoto()
        await window.refresh(sinceLayoutBelow: 2)
        await window.reload()
        #expect(window.layout?.seq == 2)
        #expect(window.bands.count == 40)
    }

    @Test func monthsOfChangedPhotosAreNotMixed() async throws {
        let window = await window(DatedPhotos(total: 250, perSection: 10, changesAfter: 1), .all)
        #expect(try await window.months() == nil)
    }

    @Test func aHeadingCoversPhotosThatWereNeverOnScreen() async throws {
        let window = await window(DatedPhotos(total: 1500, perSection: 700), .days)
        let band = try #require(window.bands.dropFirst().first)
        let tiles = try await window.tiles(in: band)
        #expect(tiles?.map(\.id) == Array(700 ..< 1400))
    }

    @Test func aHeadingWhosePhotosChangedSelectsNothing() async throws {
        let window = await window(DatedPhotos(total: 1500, perSection: 700, changesAfter: 1), .days)
        let band = try #require(window.bands.first)
        #expect(try await window.tiles(in: band) == nil)
    }
}

@Test @MainActor func unreadWindowHasNoPhotosAndNoFailure() async {
    let window = PhotoWindow.unread()
    window.resize(3)
    window.show([1, 2, 3])
    await window.refresh(sinceLayoutBelow: 1)
    #expect(window.layout == nil)
    #expect(window.rowCount == 0)
    #expect(window.failure == nil)
}
