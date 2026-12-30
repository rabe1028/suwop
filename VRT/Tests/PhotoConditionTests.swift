import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoConditionTests: XCTestCase {
    func testNothingChosenAsksForEveryPhoto() {
        XCTAssertNil(PhotoConditions([]))
        XCTAssertEqual(PhotoConditions([], hidingScreenshots: true)?.hideScreenshots, true)
        XCTAssertNil(PhotoConditions([.favorite])?.hideScreenshots)
    }

    func testEveryChoiceReachesItsOwnField() throws {
        let asked = try XCTUnwrap(PhotoConditions([
            .favorite, .edited, .withoutAlbum, .kind(.panoramas), .kind(.live), .rating(atLeast: 4),
            .keyword("海"), .keyword("夏"), .person(id: "1", scope: "home", name: "花子"), .label(.receipts),
        ]))
        XCTAssertEqual(asked.favorite, true)
        XCTAssertEqual(asked.edited, true)
        XCTAssertEqual(asked.withoutAlbum, true)
        XCTAssertEqual(asked.kinds, [.panoramas, .live])
        XCTAssertEqual(asked.minimumRating, 4)
        XCTAssertEqual(asked.ratings, [])
        XCTAssertEqual(asked.keywords, ["海", "夏"])
        XCTAssertEqual(asked.people.map(\.id), ["1"])
        XCTAssertEqual(asked.people.map(\.scope), ["home"])
        XCTAssertEqual(asked.labels, [.receipts])
        XCTAssertEqual(PhotoConditions([.unrated])?.ratings, [0])
    }

    func testAnotherRatingTakesThePlaceOfTheFirst() {
        var chosen: [PhotoCondition] = [.rating(atLeast: 3), .favorite]
        chosen[contains: .rating(atLeast: 5)] = true
        XCTAssertEqual(chosen, [.favorite, .rating(atLeast: 5)])
        chosen[contains: .unrated] = true
        XCTAssertEqual(chosen, [.favorite, .unrated])
        chosen.rating = nil
        XCTAssertEqual(chosen, [.favorite])
    }

    func testAChoiceIsMadeOnceAndLeftAlone() {
        var chosen: [PhotoCondition] = []
        chosen[contains: .keyword("海")] = true
        chosen[contains: .keyword("海")] = true
        chosen[contains: .kind(.videos)] = true
        XCTAssertEqual(chosen, [.keyword("海"), .kind(.videos)])
        chosen[contains: .keyword("山")] = false
        XCTAssertEqual(chosen.count, 2)
        chosen[contains: .keyword("海")] = false
        XCTAssertEqual(chosen, [.kind(.videos)])
    }

    func testAChosenKindStaysOnOfferWithoutPhotos() async throws {
        let library = try await DatedLibrary([0, 1])
        let counts = KindCounts()
        let spec = BrowserOptions(filter: .all, query: "", sort: .newest)
        let reader = try library.query
        await counts.follow(.init(spec, reader: reader, seq: 0), spec: spec, reader: reader)
        XCTAssertEqual(counts.kinds.map(\.kind), [.photos])
        XCTAssertEqual(counts.kinds.map(\.count), [2])
        let offered = counts.offered(with: [.photos, .raw])
        XCTAssertEqual(offered.map(\.kind), [.photos, .raw])
        XCTAssertEqual(offered.map(\.count), [2, 0])
    }

    func testCountsAreReadAgainForOtherPhotosAndNotForAnotherOrder() async throws {
        let library = try await DatedLibrary([0, 1])
        let reader = try library.query
        let counts = KindCounts()
        var asked: KindCounts.Question?
        var readings = 0
        let elsewhere = GalleryDestinationKey(provider: .immich, scope: "elsewhere")
        for (browse, found, reading) in [
            (LibraryBrowse(conditions: [.kind(.photos)]), [2], 1),
            (LibraryBrowse(conditions: [.kind(.photos)], sort: .oldest), [2], 1),
            (LibraryBrowse(conditions: [.kind(.photos)], destination: elsewhere), [], 2),
            (LibraryBrowse(conditions: [.kind(.photos)]), [2], 3),
            (LibraryBrowse(conditions: [.kind(.photos)], originalMatch: .matchingCopies), [], 4),
            (LibraryBrowse(conditions: [.kind(.photos)], hidesScreenshots: true), [2], 5),
        ] {
            let question = KindCounts.Question(browse.options, reader: reader, seq: 0)
            if question != asked {
                asked = question
                readings += 1
                await counts.follow(question, spec: browse.options, reader: reader)
            }
            XCTAssertEqual(counts.kinds.map(\.count), found.map(Int64.init))
            XCTAssertEqual(readings, reading)
        }
    }

    func testHiddenScreenshotsLeaveTheCountsOfOtherKinds() async throws {
        let library = try await DatedLibrary([0, 1, 2], facts: [0: AssetMetadata(kinds: [.screenshots])])
        let reader = try library.query
        let counts = KindCounts()
        for (hides, photos) in [(false, 3), (true, 2), (false, 3)] {
            let spec = LibraryBrowse(hidesScreenshots: hides).options
            await counts.follow(.init(spec, reader: reader, seq: 0), spec: spec, reader: reader)
            let found = Dictionary(uniqueKeysWithValues: counts.kinds.map { ($0.kind, $0.count) })
            XCTAssertEqual(found, [.photos: Int64(photos), .screenshots: 1])
        }
    }

    func testCountsAreReadAgainForAnotherWordAndNotForAnotherAlbumOrder() async throws {
        let library = try await DatedLibrary([0, 1])
        let reader = try library.query
        let counts = KindCounts()
        var spec = BrowserOptions(filter: .all, query: "photo", sort: .newest)
        let first = KindCounts.Question(spec, reader: reader, seq: 0)
        await counts.follow(first, spec: spec, reader: reader)
        XCTAssertEqual(counts.kinds.map(\.count), [2])
        spec.query = "photo-1"
        let second = KindCounts.Question(spec, reader: reader, seq: 0)
        XCTAssertNotEqual(second, first)
        await counts.follow(second, spec: spec, reader: reader)
        XCTAssertEqual(counts.kinds.map(\.count), [1])
        spec.albumOrder = .oldest
        XCTAssertEqual(KindCounts.Question(spec, reader: reader, seq: 0), second)
    }
}
