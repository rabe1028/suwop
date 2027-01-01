import Foundation
import Observation
import SuwopShell

struct SuggestionQuestion: Equatable {
    let search: SuggestionSearch
    private let photos: Data?
    private let catalog: ObjectIdentifier?

    init(_ search: SuggestionSearch, reader: LibraryQuery?) {
        self.search = search
        photos = search.spec.photosAskedFor
        catalog = reader.map(ObjectIdentifier.init)
    }

    /// Counts do not depend on the word that is being typed.
    func countsTheSamePhotos(as other: Self) -> Bool {
        photos == other.photos && catalog == other.catalog
    }

    static func == (one: Self, other: Self) -> Bool {
        one.countsTheSamePhotos(as: other) && one.search.word == other.search.word
            && one.search.axes == other.search.axes && one.search.limit == other.search.limit
    }
}

/// A read goes on after nobody waits for it, and holds back the photos on screen if several run at once.
/// So the next one starts only when it has ended.
@Observable @MainActor final class SuggestionReads {
    typealias Read = @MainActor (SuggestionSearch) async throws -> SuggestionReply

    private(set) var answered: (question: SuggestionQuestion, suggestions: [SearchSuggestion])?
    @ObservationIgnored private var reading: Task<SuggestionReply?, Never>?
    @ObservationIgnored private let pause: Duration
    @ObservationIgnored private let interval: Duration

    init(pause: Duration = .milliseconds(300), interval: Duration = .seconds(2)) {
        self.pause = pause
        self.interval = interval
    }

    func suggestions(for question: SuggestionQuestion) -> [SearchSuggestion] {
        guard let answered, answered.question.countsTheSamePhotos(as: question) else { return [] }
        return answered.suggestions
    }

    /// Reads once typing pauses, and again when the catalog changes, but not more often than the interval.
    /// Out of sight nothing is kept, because a name may belong only to photos that are hidden by then.
    func follow(_ question: SuggestionQuestion?, in library: LibraryModel) async {
        guard let question, let reader = library.query else {
            answered = nil
            return
        }
        var typing = true
        while !Task.isCancelled {
            let seq = library.catalogSeq
            await answer(question, afterTyping: typing) { try await reader.suggestions($0) }
            typing = false
            try? await Task.sleep(for: interval)
            for await next in library.$catalogSeq.values where next != seq {
                break
            }
        }
    }

    func answer(_ question: SuggestionQuestion, afterTyping: Bool = true, read: @escaping Read) async {
        if afterTyping {
            try? await Task.sleep(for: pause)
        }
        guard !Task.isCancelled else { return }
        _ = await reading?.value
        guard !Task.isCancelled else { return }
        let next = Task { try? await read(question.search) }
        reading = next
        let reply = await next.value
        guard !Task.isCancelled else { return }
        answered = (question, reply?.suggestions ?? [])
    }
}
