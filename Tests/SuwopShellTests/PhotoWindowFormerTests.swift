@testable import SuwopShell
import Testing

private actor Album: WindowReading {
    enum Tiles {
        case current, unreadable, outdated
    }

    private var ids: [Int64]
    private var seq: Int64 = 1
    private var tiles = Tiles.current
    private var holding = false
    private var held: [CheckedContinuation<Void, Never>] = []
    private var asked: (@Sendable () async -> Void)?
    private(set) var requests: [[Int64]] = []

    init(_ ids: [Int64]) {
        self.ids = ids
    }

    func hide(_ hidden: Set<Int64>) {
        ids.removeAll { hidden.contains($0) }
        seq += 1
    }

    func show(_ shown: [Int64]) {
        ids = shown
        seq += 1
    }

    func answer(_ tiles: Tiles) {
        self.tiles = tiles
    }

    func whenAsked(_ asked: @escaping @Sendable () async -> Void) {
        self.asked = asked
    }

    func hold() {
        holding = true
    }

    func release() {
        holding = false
        held.forEach { $0.resume() }
        held = []
    }

    func layout(_: GalleryLayout) -> WindowLayout {
        let total = Int64(ids.count)
        return WindowLayout(
            counts: LibraryCounts(favorites: 0, live: 0, raw: 0, total: total, videos: 0),
            sections: ids.isEmpty ? 0 : 1,
            seq: seq,
            total: total
        )
    }

    func sections(_: DateSections) -> SectionPage {
        let sections = ids.first.map { [DateSection(count: Int64(ids.count), start: Cursor(id: $0))] }
        return SectionPage(sections: sections ?? [], seq: seq)
    }

    func page(_ request: GalleryPage) async -> TilePage {
        if holding {
            await withCheckedContinuation { held.append($0) }
        }
        return TilePage(seq: seq, tiles: ids.dropFirst(Int(request.skip)).prefix(256).map { photo($0) })
    }

    func tiles(_ request: PhotoTiles) async throws -> TilePage {
        requests.append(request.ids.sorted())
        let asked = asked
        self.asked = nil
        await asked?()
        if tiles == .unreadable {
            throw SuwopError("Unreadable")
        }
        let shown = request.ids.filter(ids.contains)
        return TilePage(seq: tiles == .outdated ? seq - 1 : seq, tiles: shown.map { photo($0, badges: 1) })
    }

    private func photo(_ id: Int64, badges: Int64 = 0) -> PhotoTile {
        PhotoTile(
            badges: badges,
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
    }

    func sectionHint(_: PositionOf) -> SectionHint {
        SectionHint(seq: seq)
    }

    func position(_: PositionOf) -> PhotoPosition {
        PhotoPosition(index: 0, seq: seq)
    }

    func delta(_: WindowDelta) -> WindowDeltaReply {
        .layout(.init(seq: seq))
    }
}

@MainActor struct PhotoWindowFormerTests {
    private func window(_ album: Album, grouping: Grouping = .all, rows: [Int] = [1, 2]) async throws -> PhotoWindow {
        let window = PhotoWindow(
            query: album,
            request: .init(grouping: grouping, spec: .init(filter: .all, query: "", sort: .newest)),
            preloadFirstRow: false
        )
        await window.reload()
        window.show(rows)
        for _ in 0 ..< 500 where window.visibleTile == nil {
            try await Task.sleep(for: .milliseconds(2))
        }
        _ = try #require(window.visibleTile)
        await album.hold()
        return window
    }

    private func drawn(_ window: PhotoWindow) -> [Int64?] {
        (1 ... 2).flatMap { row in (0 ..< 4).map { window.drawnTile(row: row, column: $0)?.id } }
    }

    @Test(arguments: [Grouping.all, .days])
    func aHiddenPhotoLeavesAnEmptyPlaceBetweenItsNeighbours(grouping: Grouping) async throws {
        let album = Album(Array(0 ..< 8))
        let window = try await window(album, grouping: grouping)
        await album.hide([2])
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.layout?.total == 7)
        #expect(drawn(window) == [0, 1, nil, 3, 4, 5, 6, nil])
        #expect(window.drawnTile(row: 1, column: 0)?.badges == 1)
        #expect(await album.requests == [Array(0 ..< 8)])
        await album.release()
        for _ in 0 ..< 500 where window.tile(row: 1, column: 2) == nil {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(drawn(window) == [0, 1, 3, 4, 5, 6, 7, nil])
    }

    @Test func aHiddenLastPhotoIsNotDrawnBelowTheOthers() async throws {
        let album = Album(Array(0 ..< 6))
        let window = try await window(album)
        await album.hide([5])
        await window.refresh(sinceLayoutBelow: 2)
        #expect(drawn(window) == [0, 1, 2, 3, 4, nil, nil, nil])
        await album.release()
    }

    @Test func aPlaceWithoutAPhotoStaysEmptyAlthoughItsFormerPhotoIsShown() async throws {
        let album = Album(Array(0 ..< 6))
        let window = try await window(album)
        await album.hide([0])
        await window.refresh(sinceLayoutBelow: 2)
        #expect(drawn(window) == [nil, 1, 2, 3, 4, nil, nil, nil])
        await album.release()
    }

    @Test func photosOutOfSightAreForgotten() async throws {
        let album = Album(Array(0 ..< 6))
        let window = try await window(album)
        await window.reload()
        #expect(drawn(window) == [0, 1, 2, 3, 4, 5, nil, nil])
        window.show([])
        #expect(drawn(window) == Array(repeating: nil, count: 8))
        await album.release()
    }

    @Test func hiddenPhotosDoNotReturnWithTheOthers() async throws {
        let album = Album(Array(0 ..< 6))
        let window = try await window(album)
        await album.show([])
        await window.refresh(sinceLayoutBelow: 2)
        window.show([])
        await album.show([6, 7])
        await window.refresh(sinceLayoutBelow: 3)
        #expect(window.layout?.total == 2)
        #expect(drawn(window) == Array(repeating: nil, count: 8))
        await album.release()
    }

    @Test(arguments: [Album.Tiles.unreadable, .outdated])
    fileprivate func photosThatCannotBeConfirmedAreNotDrawn(tiles: Album.Tiles) async throws {
        let album = Album(Array(0 ..< 6))
        let window = try await window(album)
        await album.answer(tiles)
        await album.hide([2])
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.layout?.total == 5)
        #expect(window.failure == nil)
        #expect(drawn(window) == Array(repeating: nil, count: 8))
        await album.release()
    }

    @Test func everyFollowingReloadConfirmsThePhotosAgain() async throws {
        let album = Album(Array(0 ..< 8))
        let window = try await window(album)
        await album.show(Array(0 ..< 9))
        await window.refresh(sinceLayoutBelow: 2)
        #expect(drawn(window) == [0, 1, 2, 3, 4, 5, 6, 7])
        await album.hide([2])
        await window.refresh(sinceLayoutBelow: 3)
        #expect(drawn(window) == [0, 1, nil, 3, 4, 5, 6, 7])
        await album.answer(.unreadable)
        await album.show(Array(3 ..< 9))
        await window.refresh(sinceLayoutBelow: 4)
        #expect(drawn(window) == Array(repeating: nil, count: 8))
        await album.release()
    }

    @Test func aChangeWhileThePhotosAreConfirmedIsReadToo() async throws {
        let album = Album(Array(0 ..< 8))
        let window = try await window(album)
        await album.hide([2])
        await album.whenAsked {
            await album.hide([3])
            await window.refresh(sinceLayoutBelow: 3)
        }
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.layout?.seq == 3)
        #expect(drawn(window) == [0, 1, nil, nil, 4, 5, nil, nil])
        await album.release()
    }

    @Test func photosConfirmedForOtherColumnsAreNotDrawn() async throws {
        let album = Album(Array(0 ..< 8))
        let window = try await window(album)
        await album.hide([2])
        await album.whenAsked { await window.resize(3) }
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.width == 3)
        #expect((1 ... 3).allSatisfy { row in (0 ..< 3).allSatisfy { window.drawnTile(row: row, column: $0) == nil } })
        await album.release()
    }

    @Test func aClosedWindowDrawsNothingAfterTheConfirmation() async throws {
        let album = Album(Array(0 ..< 8))
        let window = try await window(album)
        await album.whenAsked { await window.close() }
        await window.reload()
        #expect(window.layout == nil)
        #expect(drawn(window) == Array(repeating: nil, count: 8))
        await album.release()
    }

    @Test func morePhotosThanOneQueryAllowsAreNotKept() async throws {
        let album = Album(Array(0 ..< 600))
        let window = try await window(album, rows: Array(1 ... 150))
        await album.release()
        for _ in 0 ..< 500 where window.tile(row: 150, column: 3) == nil {
            try await Task.sleep(for: .milliseconds(2))
        }
        #expect(window.drawnTile(row: 150, column: 3)?.id == 599)
        await album.hold()
        await album.hide([2])
        await window.refresh(sinceLayoutBelow: 2)
        #expect(window.layout?.total == 599)
        #expect(await album.requests.isEmpty)
        #expect(drawn(window) == Array(repeating: nil, count: 8))
        await album.release()
    }
}
