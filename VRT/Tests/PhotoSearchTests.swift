import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoSearchTests: XCTestCase {
    func testTypedDateFindsThePhotosOfThatTime() async throws {
        let library = try await DatedLibrary([0, 1, 40, 400])
        let search = PhotoSearch()
        search.typed = "2025年"
        await answer(search, in: library)
        XCTAssertNil(search.failure)
        XCTAssertEqual(search.answer?.window?.layout?.total, 2)
        search.narrow(by: "11月")
        XCTAssertEqual(search.typed, "2025年 11月")
        await answer(search, in: library)
        XCTAssertEqual(search.answer?.window?.layout?.total, 1)
    }

    func testNothingTypedOffersPeriodsWithoutListingPhotos() async throws {
        let library = try await DatedLibrary([0, 1, 40, 400])
        let search = PhotoSearch()
        await answer(search, in: library)
        XCTAssertNil(search.answer?.window)
        let periods = try XCTUnwrap(search.answer?.outline.periods)
        XCTAssertEqual(periods.map(\.count).reduce(0, +), 4)
        for period in periods {
            search.typed = period.phrase
            await answer(search, in: library)
            XCTAssertEqual(search.answer?.window?.layout?.total, period.count, period.phrase)
        }
    }

    func testCancelledQuestionKeepsThePreviousAnswer() async throws {
        let library = try await DatedLibrary([0, 1])
        let search = PhotoSearch()
        search.typed = "photo"
        await answer(search, in: library)
        let before = search.answer?.request
        search.typed = "photo-1"
        let typing = Task { await answer(search, in: library) }
        typing.cancel()
        await typing.value
        XCTAssertEqual(search.answer?.request, before)
        await answer(search, in: library)
        XCTAssertEqual(search.answer?.window?.layout?.total, 1)
    }

    func testAnswerFollowsPhotosThatArriveLater() async throws {
        let library = try await DatedLibrary([0, 400])
        let search = PhotoSearch()
        search.typed = "2024年"
        await answer(search, in: library)
        XCTAssertEqual(search.answer?.window?.layout?.total, 1)
        try await library.contain([0, 400, 401])
        try await eventually { search.answer?.window?.layout?.total == 2 }
    }

    func testPhotosWithSimilarContentAreListedFromTheClosest() async throws {
        let library = try await DatedLibrary(Array(0 ..< 70))
        let store = try LocalStore(root: library.root)
        try await SyntheticContent.index(store)
        let semantic = SyntheticContent.search(in: store)
        semantic.library = library.model
        await semantic.restore()
        XCTAssertTrue(semantic.canSearch)
        let search = PhotoSearch()
        search.typed = "海"
        await answer(search, in: library)
        await search.relate(using: semantic)
        XCTAssertNil(search.relatedFailure)
        XCTAssertFalse(search.relating)
        let closest = (0 ..< 70).sorted { $0 * 37 % 101 < $1 * 37 % 101 }.prefix(60)
        XCTAssertEqual(search.related.map(\.preview.key), closest.map(DatedLibrary.key))
    }

    func testReturningToAnEarlierSearchEndsTheWait() async throws {
        let library = try await DatedLibrary(Array(0 ..< 10))
        let store = try LocalStore(root: library.root)
        try await SyntheticContent.index(store)
        let semantic = SyntheticContent.search(in: store)
        semantic.library = library.model
        await semantic.restore()
        let search = PhotoSearch()
        search.typed = "海"
        await answer(search, in: library)
        await search.relate(using: semantic)
        let found = search.related.map(\.id)
        XCTAssertFalse(found.isEmpty)

        search.typed = "山"
        await answer(search, in: library)
        let comparing = Task { await search.relate(using: semantic) }
        try await eventually { search.relating }
        comparing.cancel()
        await comparing.value
        search.typed = "海"
        await answer(search, in: library)
        await search.relate(using: semantic)
        XCTAssertFalse(search.relating)
        XCTAssertEqual(search.related.map(\.id), found)
    }

    func testPhotosOfAnEarlierSearchAreNotOfferedForTheNext() async throws {
        let library = try await DatedLibrary(Array(0 ..< 10))
        let store = try LocalStore(root: library.root)
        try await SyntheticContent.index(store)
        let semantic = SyntheticContent.search(in: store)
        semantic.library = library.model
        await semantic.restore()
        let search = PhotoSearch()
        search.typed = "海"
        await answer(search, in: library)
        await search.relate(using: semantic)
        XCTAssertTrue(search.relatedIsCurrent)
        XCTAssertFalse(search.related.isEmpty)

        search.typed = "1990年 海"
        await answer(search, in: library)
        XCTAssertFalse(search.relatedIsCurrent)
        await search.relate(using: nil)
        XCTAssertTrue(search.related.isEmpty)
    }

    func testRelatedPhotosLeaveWithTheConditionTheyMet() async throws {
        let library = try await DatedLibrary([0, 1, 2], favorites: [0, 1])
        let store = try LocalStore(root: library.root)
        try await SyntheticContent.index(store)
        let semantic = SyntheticContent.search(in: store)
        semantic.library = library.model
        await semantic.restore()
        let search = PhotoSearch()
        search.typed = "海 お気に入り"
        await answer(search, in: library)
        await search.relate(using: semantic)
        XCTAssertEqual(Set(search.related.map(\.preview.key)), Set([0, 1].map(DatedLibrary.key)))
        try await library.contain([0, 1, 2], favorites: [1])
        await search.refreshRelated(library: library.model)
        XCTAssertEqual(search.related.map(\.preview.key), [DatedLibrary.key(1)])
    }

    func testASearchThatWasDroppedIsAskedAgain() async throws {
        let library = try await DatedLibrary(Array(0 ..< 10))
        let store = try LocalStore(root: library.root)
        try await SyntheticContent.index(store)
        let gate = ComparisonGate()
        let semantic = SyntheticContent.search(in: store) { await gate.pass() }
        semantic.library = library.model
        await semantic.restore()
        let earlier = Task { try await semantic.similar(to: "山") }
        try await eventually { semantic.busy }

        let search = PhotoSearch()
        search.typed = "海"
        await answer(search, in: library)
        let comparing = Task { await search.relate(using: semantic) }
        try await eventually { search.relating }
        try await eventually {
            semantic.presentContentSearch(sceneID: "test", presented: true)
            semantic.presentContentSearch(sceneID: "test", presented: false)
            return !search.relating
        }
        await comparing.value
        XCTAssertTrue(search.related.isEmpty)
        gate.open()
        _ = await earlier.result

        await search.relate(using: semantic)
        XCTAssertEqual(search.related.count, 10)
        XCTAssertNil(search.relatedFailure)
    }

    func testAPhotoHiddenWhileTheAnswerArrivesIsNotListed() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let tiles = try await [library.tile(2), library.tile(1), library.tile(0)]
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let found = try await PhotoSearch.photos(in: library.model, matching: spec) {
            try await library.contain([0, 2])
            return tiles.map { SemanticHit(asset: $0.preview.key, distance: 0, tile: $0) }
        }
        XCTAssertEqual(found.map(\.id), [tiles[0].id, tiles[2].id])
    }

    func testPhotosThatCannotBeConfirmedAreRemovedUntilTheNextSearch() async throws {
        let library = try await DatedLibrary(Array(0 ..< 10))
        let store = try LocalStore(root: library.root)
        try await SyntheticContent.index(store)
        let semantic = SyntheticContent.search(in: store)
        semantic.library = library.model
        await semantic.restore()
        let search = PhotoSearch()
        search.typed = "海"
        await answer(search, in: library)
        await search.relate(using: semantic)
        XCTAssertEqual(search.related.count, 10)

        let query = library.model.query
        library.model.query = try await Self.endedQuery()
        let refresh = Task { await search.refreshRelated(library: library.model) }
        refresh.cancel()
        await refresh.value
        XCTAssertEqual(search.related.count, 10, "A read that was called off says nothing")
        await search.refreshRelated(library: library.model)
        XCTAssertTrue(search.related.isEmpty)

        library.model.query = query
        await search.relate(using: semantic)
        XCTAssertEqual(search.related.count, 10)
    }

    private static func endedQuery() async throws -> LibraryQuery {
        let runtime = try RustRuntime(root: FixtureCatalog.directory())
        let snapshot = try await runtime.snapshot()
        return try XCTUnwrap(snapshot.query)
    }

    func testRelativeDaysFollowTheCalendar() async throws {
        let library = try await DatedLibrary([0])
        let search = PhotoSearch()
        search.typed = "今日"
        await answer(search, in: library)
        let request = search.request(for: library.model)
        search.followDay()
        XCTAssertEqual(search.request(for: library.model), request)

        for (name, found) in [("Pacific/Kiritimati", 1), ("Pacific/Pago_Pago", 0)] {
            let day = try LocalDay(of: DatedLibrary.newest, in: XCTUnwrap(TimeZone(identifier: name)))
            search.followDay(day)
            await answer(search, in: library)
            XCTAssertEqual(search.answer?.spec.timeZone, name)
            XCTAssertEqual(search.answer?.spec.referenceDay, day.number)
            XCTAssertEqual(search.answer?.window?.layout?.total, Int64(found), name)
        }
    }

    func testADayBeginsAtMidnightInItsZone() throws {
        let evening = Date(timeIntervalSince1970: 1_767_193_200)
        for (zone, number) in [("UTC", 20_251_231), ("Asia/Tokyo", 20_260_101)] {
            XCTAssertEqual(try LocalDay(of: evening, in: XCTUnwrap(TimeZone(identifier: zone))).number, Int64(number))
        }
    }

    func testCopiesOfOnePhotoAreListedOnce() async throws {
        let library = try await DatedLibrary([0, 1])
        let (first, second) = try await (library.tile(0), library.tile(1))
        let hits = [first, second, first].enumerated().map { place, tile in
            SemanticHit(
                asset: AssetKey(provider: .apple, scope: "test", assetID: "copy-\(place)"),
                distance: Double(place),
                tile: tile
            )
        }
        XCTAssertEqual(PhotoSearch.distinctPhotos(hits).map(\.id), [first.id, second.id])
    }

    private func answer(_ search: PhotoSearch, in library: DatedLibrary) async {
        await search.answer(search.request(for: library.model), library: library.model)
    }
}

@MainActor
private final class ComparisonGate {
    private var isOpen = false

    func open() {
        isOpen = true
    }

    func pass() async {
        while !isOpen {
            try? await Task.sleep(for: .milliseconds(5))
        }
    }
}
