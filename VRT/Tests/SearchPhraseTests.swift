import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class SearchPhraseTests: XCTestCase {
    private let suite = "jp.rabe1028.suwop.tests.\(UUID().uuidString)"
    private let day = LocalDay()

    override func tearDown() async throws {
        UserDefaults.standard.removePersistentDomain(forName: suite)
    }

    func testTokensAskByConditionAndByWord() {
        let phrase = SearchPhrase(text: "夏", tokens: [
            .condition(.person(id: "1", scope: "home", name: "花子")), .place("京都"), .year("2025年"),
        ])
        let spec = phrase.options(on: day, sort: .oldest)
        XCTAssertEqual(spec.query, "夏 京都 2025年")
        XCTAssertEqual(spec.conditions?.people.map(\.id), ["1"])
        XCTAssertEqual(spec.sort, .oldest)
        XCTAssertNil(spec.source)
        XCTAssertNil(spec.albumOrder)
        XCTAssertEqual(phrase.title, "花子 京都 2025年 夏")
        XCTAssertNil(SearchPhrase(text: "夏").options(on: day, sort: .newest).conditions)
    }

    func testAnAlbumTakesThePlaceOfTheFirstAndIsOrderedByDate() {
        var phrase = SearchPhrase(tokens: [.album(DatedLibrary.album, title: "旅行"), .condition(.rating(atLeast: 3))])
        let other = AlbumKey(provider: .apple, scope: "test", albumID: "other")
        phrase.add(.album(other, title: "家族"))
        phrase.add(.condition(.unrated))
        XCTAssertEqual(phrase.tokens, [.album(other, title: "家族"), .condition(.unrated)])
        XCTAssertEqual(phrase.sorts, [.newest, .oldest])
        let spec = phrase.options(on: day, sort: .newest)
        XCTAssertEqual(spec.albumOrder, .newest)
        guard case .album(other)? = spec.source else { return XCTFail("The photos come from the album") }
    }

    func testKindsAreCountedByFormatOnceTheyAreKnown() {
        let files = [SearchKind(count: 2, filter: .favorites), SearchKind(count: 3, filter: .videos)]
        let unread = SearchOutlineReply(content: "", kinds: files, seq: 0)
        XCTAssertEqual(unread.choices(besides: []).map(\.condition), [.favorite, .kind(.videos)])
        let read = SearchOutlineReply(
            content: "",
            kinds: files,
            media: [.init(count: 3, kind: .videos), .init(count: 1, kind: .panoramas)],
            seq: 0
        )
        XCTAssertEqual(
            read.choices(besides: [.condition(.kind(.videos))]).map(\.condition), [.favorite, .kind(.panoramas)]
        )
        XCTAssertEqual(read.choices(besides: []).map(\.count), [2, 3, 1])
    }

    func testFormerSearchesAreKeptWithTheirTokens() throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        settings.set(["海", "京都"], forKey: RecentSearches.formerSetting)
        var recent = RecentSearches(settings: settings)
        XCTAssertEqual(recent.phrases, [SearchPhrase(text: "海"), SearchPhrase(text: "京都")])
        let phrase = SearchPhrase(
            text: "夏",
            tokens: [.condition(.kind(.live)), .album(DatedLibrary.album, title: "旅行")]
        )
        recent.add(phrase)
        recent.add(SearchPhrase())
        XCTAssertEqual(
            RecentSearches(settings: settings).phrases, [phrase, SearchPhrase(text: "海"), SearchPhrase(text: "京都")]
        )
        recent.removeAll()
        XCTAssertEqual(RecentSearches(settings: settings).phrases, [])
    }

    func testResultsFollowTheChosenOrder() async throws {
        let library = try await DatedLibrary([0, 1, 40])
        let search = PhotoSearch()
        search.typed = "photo"
        for (sort, first) in [(PhotoSort.newest, 0), (.oldest, 40)] {
            search.sort = sort
            await search.answer(search.request(for: library.model), library: library.model)
            let window = try XCTUnwrap(search.answer?.window)
            XCTAssertEqual(window.tile(row: 1, column: 0)?.preview.key, DatedLibrary.key(first))
        }
    }
}
