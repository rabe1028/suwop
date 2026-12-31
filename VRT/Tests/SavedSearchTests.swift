import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class SavedSearchTests: XCTestCase {
    private let suite = "jp.rabe1028.suwop.tests.\(UUID().uuidString)"

    override func tearDown() async throws {
        UserDefaults.standard.removePersistentDomain(forName: suite)
    }

    func testASavedSearchIsThereTheNextTime() throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        let saved = SavedSearches(settings: settings)
        var search = SavedSearch(name: " 海の写真 ", phrase: phrase, sort: .oldest)
        saved.save(search)
        saved.save(SavedSearch(name: "京都", phrase: SearchPhrase(tokens: [.place("京都")])))
        search.name = "海の写真"
        XCTAssertEqual(SavedSearches(settings: settings).searches.first, search)
        XCTAssertEqual(SavedSearches(settings: settings).searches.map(\.name), ["海の写真", "京都"])
    }

    func testAChangeTakesThePlaceOfTheSavedSearch() throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        let saved = SavedSearches(settings: settings)
        let first = SavedSearch(name: "海", phrase: phrase)
        saved.save(first)
        saved.save(SavedSearch(name: "京都", phrase: SearchPhrase(text: "京都")))
        var changed = first
        changed.name = "夏の海"
        changed.phrase.conditions = [.kind(.videos)]
        saved.save(changed)
        XCTAssertEqual(saved.searches.map(\.name), ["夏の海", "京都"])
        XCTAssertEqual(saved[first.id]?.phrase.conditions, [.kind(.videos)])
        saved.remove(first.id)
        XCTAssertNil(saved[first.id])
        XCTAssertEqual(SavedSearches(settings: settings).searches.map(\.name), ["京都"])
    }

    func testASearchThatCannotBeReadIsKeptAsItWas() throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        let sea = SavedSearch(name: "海", phrase: phrase)
        let kyoto = SavedSearch(name: "京都", phrase: SearchPhrase(text: "京都"))
        let unreadable = Data(#"{"name":"later"}"#.utf8)
        let stored = try [JSONEncoder().encode(sea), unreadable, JSONEncoder().encode(kyoto)]
        settings.set(stored, forKey: SavedSearches.setting)
        let saved = SavedSearches(settings: settings)
        XCTAssertEqual(saved.searches, [sea, kyoto])
        let summer = SavedSearch(name: "夏", phrase: SearchPhrase(text: "夏"))
        saved.save(summer)
        XCTAssertEqual(try Array(stores(settings).dropLast()), stored)
        XCTAssertEqual(SavedSearches(settings: settings).searches, [sea, kyoto, summer])
        saved.remove(sea.id)
        saved.remove(summer.id)
        XCTAssertEqual(try stores(settings), Array(stored.dropFirst()))
        XCTAssertEqual(SavedSearches(settings: settings).searches, [kyoto])
    }

    func testANameAndSomethingToSearchForAreNeeded() throws {
        let saved = try SavedSearches(settings: XCTUnwrap(UserDefaults(suiteName: suite)))
        saved.save(SavedSearch(name: "  ", phrase: phrase))
        saved.save(SavedSearch(name: "海", phrase: SearchPhrase()))
        XCTAssertEqual(saved.searches, [])
        saved.save(SavedSearch(name: "海", phrase: phrase))
        XCTAssertEqual(saved.searches.count, 1)
    }

    func testChoosingConditionsLeavesTheAlbumAndThePlace() {
        let album = SearchToken.album(DatedLibrary.album, title: "旅行")
        var phrase = SearchPhrase(tokens: [.condition(.favorite), album, .place("京都")])
        phrase.conditions = [.edited, .rating(atLeast: 4)]
        XCTAssertEqual(phrase.tokens, [album, .place("京都"), .condition(.edited), .condition(.rating(atLeast: 4))])
        phrase.conditions = []
        XCTAssertEqual(phrase.tokens, [album, .place("京都")])
    }

    func testAnOrderThatNoLongerAppliesIsLeft() {
        let phrase = SearchPhrase(tokens: [.album(DatedLibrary.album, title: "旅行")])
        let search = SavedSearch(name: "旅行", phrase: phrase, sort: .name)
        XCTAssertEqual(search.options(on: LocalDay()).sort, .newest)
    }

    private func stores(_ settings: UserDefaults) throws -> [Data] {
        try XCTUnwrap(settings.array(forKey: SavedSearches.setting) as? [Data])
    }

    private var phrase: SearchPhrase {
        SearchPhrase(text: "海", tokens: [.condition(.kind(.live)), .condition(.keyword("夏"))])
    }
}
