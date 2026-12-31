import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class SuggestionReadTests: XCTestCase {
    func testAnAnswerToAnEarlierWordIsNeverShown() async throws {
        let library = HeldReads()
        let reads = SuggestionReads(pause: .zero)
        let earlier = Task { await reads.answer(question("京"), read: library.read) }
        try await eventually { library.asked == ["京"] }
        earlier.cancel()
        let later = Task { await reads.answer(question("海"), read: library.read) }
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(library.asked, ["京"], "One read runs at a time")

        library.reply("京都")
        await earlier.value
        XCTAssertNil(reads.answered)
        try await eventually { library.asked == ["京", "海"] }
        XCTAssertNil(reads.answered)

        library.reply("海辺")
        await later.value
        XCTAssertEqual(reads.answered?.suggestions.map(\.text), ["海辺"])
    }

    func testOnlyTheWordAtThePauseIsRead() async throws {
        let library = HeldReads()
        let reads = SuggestionReads(pause: .milliseconds(100))
        for word in ["う", "うみ"] {
            let typing = Task { await reads.answer(question(word), read: library.read) }
            try await Task.sleep(for: .milliseconds(5))
            typing.cancel()
            await typing.value
        }
        let last = Task { await reads.answer(question("海"), read: library.read) }
        try await eventually { !library.asked.isEmpty }
        library.reply("海辺")
        await last.value
        XCTAssertEqual(library.asked, ["海"])
    }

    func testAFailedReadOffersNothing() async {
        let reads = SuggestionReads(pause: .zero)
        await reads.answer(question("海")) { _ in HeldReads.found("海辺") }
        XCTAssertEqual(reads.answered?.suggestions.count, 1)
        await reads.answer(question("海")) { _ in throw CancellationError() }
        XCTAssertEqual(reads.answered?.suggestions.count, 0)
    }

    func testCountsStayWhileTheLastWordChangesAndNotForOtherPhotos() async {
        let reads = SuggestionReads(pause: .zero)
        await reads.answer(question("海")) { _ in HeldReads.found("海辺") }
        XCTAssertEqual(reads.suggestions(for: question("海辺")).count, 1)
        XCTAssertEqual(reads.suggestions(for: question("海", after: "去年")).count, 0)
    }

    func testKeywordsFollowTheCatalogAndTheChosenConditions() async throws {
        let sea = AssetMetadata(keywords: ["海", "夏"])
        let library = try await DatedLibrary([0, 1, 2], facts: [0: sea, 1: AssetMetadata(keywords: ["海"])])
        let interval = Duration.milliseconds(500)
        let reads = SuggestionReads(pause: .zero, interval: interval)
        let question = try keywords(in: library, chosen: [.keyword("海")])
        let start = ContinuousClock.now
        let following = Task { await reads.follow(question, in: library.model) }
        try await eventually { reads.answered != nil }
        XCTAssertEqual(reads.answered?.suggestions.map(\.text), ["夏"])
        XCTAssertEqual(reads.answered?.suggestions.map(\.count), [1])
        try await library.contain([0, 1, 2], facts: [0: sea, 1: sea])
        try await eventually { reads.answered?.suggestions.map(\.count) == [2] }
        XCTAssertGreaterThanOrEqual(start.duration(to: .now), interval, "Changes in a row are read together")
        following.cancel()
        await following.value
    }

    func testAChangeAfterAQuietTimeIsReadAtOnce() async throws {
        let library = try await DatedLibrary([0, 1], facts: [0: AssetMetadata(keywords: ["海"])])
        let wait = Duration.milliseconds(1500)
        let reads = SuggestionReads(pause: wait, interval: wait)
        let question = try keywords(in: library)
        let following = Task { await reads.follow(question, in: library.model) }
        try await eventually { reads.answered?.suggestions.map(\.count) == [1] }
        try await Task.sleep(for: wait + .milliseconds(200))
        let sea = AssetMetadata(keywords: ["海"])
        try await library.contain([0, 1], facts: [0: sea, 1: sea])
        let changed = ContinuousClock.now
        try await eventually { reads.answered?.suggestions.map(\.count) == [2] }
        XCTAssertLessThan(changed.duration(to: .now), wait)
        following.cancel()
        await following.value
    }

    func testANameIsGoneOnceItsPhotoLeftWhileOutOfSight() async throws {
        let library = try await DatedLibrary([0, 1], facts: [0: AssetMetadata(keywords: ["秘密"])])
        let reads = SuggestionReads(pause: .milliseconds(100))
        let question = try keywords(in: library)
        let seen = Task { await reads.follow(question, in: library.model) }
        try await eventually { reads.answered?.suggestions.map(\.text) == ["秘密"] }
        seen.cancel()
        await reads.follow(nil, in: library.model)
        XCTAssertNil(reads.answered)
        await seen.value

        try await library.contain([1])
        XCTAssertNil(reads.answered)
        let seenAgain = Task { await reads.follow(question, in: library.model) }
        try await eventually { reads.answered != nil }
        XCTAssertEqual(reads.answered?.suggestions.map(\.text), [])
        seenAgain.cancel()
        await seenAgain.value
    }

    func testAReadThatEndsOutOfSightIsNotKept() async throws {
        let library = try await DatedLibrary([0])
        let held = HeldReads()
        let reads = SuggestionReads(pause: .zero)
        await reads.answer(question("海")) { _ in HeldReads.found("海辺") }
        let seen = Task { await reads.answer(question("京"), read: held.read) }
        try await eventually { held.asked == ["京"] }
        seen.cancel()
        await reads.follow(nil, in: library.model)
        held.reply("京都")
        await seen.value
        XCTAssertNil(reads.answered)
    }

    private func keywords(
        in library: DatedLibrary, chosen: [PhotoCondition] = []
    ) throws -> SuggestionQuestion {
        let spec = LibraryBrowse(conditions: chosen).options
        return try SuggestionQuestion(
            .init(axes: [.keyword], limit: 20, spec: spec, word: ""), reader: library.query
        )
    }

    private func question(_ word: String, after settled: String = "") -> SuggestionQuestion {
        let spec = BrowserOptions(filter: .all, query: settled, sort: .newest)
        return SuggestionQuestion(.init(limit: 3, spec: spec, word: word), reader: nil)
    }
}

/// Goes on reading after nobody waits any more, like the catalog.
@MainActor private final class HeldReads {
    private(set) var asked: [String] = []
    private var waiting: [CheckedContinuation<SuggestionReply, Never>] = []

    func read(_ search: SuggestionSearch) async -> SuggestionReply {
        asked.append(search.word)
        return await withCheckedContinuation { waiting.append($0) }
    }

    func reply(_ text: String) {
        waiting.removeFirst().resume(returning: Self.found(text))
    }

    static func found(_ text: String) -> SuggestionReply {
        SuggestionReply(seq: 0, suggestions: [.init(axis: .keyword, count: 1, text: text)])
    }
}
