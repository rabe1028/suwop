import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class SearchCandidateTests: XCTestCase {
    func testOnlyTheLastWordIsStillBeingTyped() {
        for (typed, settled, last) in [
            ("京", "", "京"), ("去年 京", "去年 ", "京"), ("去年\u{3000}京", "去年\u{3000}", "京"), ("去年 ", "去年 ", ""), ("", "", ""),
        ] {
            let words = TypedWords(typed)
            XCTAssertEqual(words.settled, settled, typed)
            XCTAssertEqual(words.last, last, typed)
        }
    }

    func testTypedWordsStayWordsUntilACandidateIsPicked() {
        let search = PhotoSearch()
        search.typed = "去年 うみ"
        XCTAssertEqual(search.phrase, SearchPhrase(text: "去年 うみ"))
        search.pick(.condition(.keyword("海")))
        XCTAssertEqual(search.phrase, SearchPhrase(text: "去年", tokens: [.condition(.keyword("海"))]))
        search.pick(.condition(.keyword("海")))
        XCTAssertEqual(search.tokens.count, 1)
    }

    func testASuggestionWithoutWhatItStandsForIsLeftOut() {
        XCTAssertNil(SearchCandidate(.init(axis: .person, count: 1, text: "花子")))
        XCTAssertNil(SearchCandidate(.init(axis: .album, count: 1, text: "旅行")))
        XCTAssertEqual(
            SearchCandidate(.init(axis: .person, count: 1, person: .init(id: "1", scope: "home"), text: "花子"))?.token,
            .condition(.person(id: "1", scope: "home", name: "花子"))
        )
        XCTAssertEqual(SearchCandidate(.init(axis: .place, count: 1, text: "京都"))?.token, .place("京都"))
    }

    func testACandidateLeavesAsManyPhotosAsItSays() async throws {
        let kyoto = AssetMetadata(city: "京都市", keywords: ["京料理"], people: [.init(id: "1", name: "京子")])
        let library = try await DatedLibrary([0, 1, 40, 400], facts: [
            0: kyoto, 1: AssetMetadata(keywords: ["京料理", "海"], kinds: [.panoramas]), 40: kyoto,
        ])
        try await library.collect([1, 40], titles: ["京都旅行"])
        var picked = Set<String>()
        for typed in ["", "京", "海 京", "20", "2025年 京", "パノ"] {
            for candidate in try await candidates(for: typed, in: library) {
                let search = PhotoSearch()
                search.typed = typed
                search.pick(candidate.token)
                await search.answer(search.request(for: library.model), library: library.model)
                XCTAssertEqual(
                    search.answer?.window?.layout?.total, candidate.count, "\(typed) → \(candidate.token.title)"
                )
                picked.insert(candidate.axis.rawValue)
            }
        }
        let axes: [SuggestionAxis] = [.person, .place, .keyword, .album, .kind, .year]
        XCTAssertEqual(picked, Set(axes.map(\.rawValue)))
    }

    private func candidates(for typed: String, in library: DatedLibrary) async throws -> [SearchCandidate] {
        let search = PhotoSearch()
        search.typed = typed
        let reads = SuggestionReads(pause: .zero)
        let reader = try library.query
        await reads.answer(search.question(for: library.model)) { try await reader.suggestions($0) }
        return search.candidates(from: reads, for: library.model)
    }
}
