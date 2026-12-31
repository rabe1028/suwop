import SuwopShell
import SwiftUI

/// Something the search could be narrowed to, with as many photos as are left once it is chosen.
struct SearchCandidate: Identifiable {
    let token: SearchToken
    let axis: SuggestionAxis
    let count: Int64

    var id: SearchToken {
        token
    }

    init?(_ suggestion: SearchSuggestion) {
        guard let token = SearchToken(suggestion) else { return nil }
        self.token = token
        axis = suggestion.axis
        count = suggestion.count
    }
}

extension PhotoSearch {
    /// Kinds and years are already on screen until a word is typed.
    func question(for library: LibraryModel) -> SuggestionQuestion {
        let words = TypedWords(typed)
        let settled = SearchPhrase(text: words.settled.trimmingCharacters(in: .whitespacesAndNewlines), tokens: tokens)
        return SuggestionQuestion(
            .init(
                axes: words.last.isEmpty ? SuggestionAxis.browsed : [],
                limit: words.last.isEmpty ? 8 : 3,
                spec: settled.options(on: request(for: library).day, sort: .newest),
                word: words.last
            ),
            reader: library.query
        )
    }

    func candidates(from reads: SuggestionReads, for library: LibraryModel) -> [SearchCandidate] {
        reads.suggestions(for: question(for: library)).compactMap(SearchCandidate.init)
    }

    /// The word that led to the candidate is replaced by it.
    func pick(_ token: SearchToken) {
        typed = TypedWords(typed).settled
        narrow(by: token)
    }
}

struct SearchCandidateReading: ViewModifier {
    @ObservedObject var model: LibraryModel
    let search: PhotoSearch
    let reads: SuggestionReads
    let visible: Bool

    func body(content: Content) -> some View {
        let question = visible ? search.question(for: model) : nil
        content.task(id: question) { await reads.follow(question, in: model) }
    }
}

struct SearchCandidateRow: View {
    @ObservedObject var model: LibraryModel
    let search: PhotoSearch
    let reads: SuggestionReads

    var body: some View {
        let candidates = search.candidates(from: reads, for: model)
        if !candidates.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("候補").font(.caption).foregroundStyle(.secondary).padding(.horizontal)
                    .accessibilityAddTraits(.isHeader)
                ScrollView(.horizontal) {
                    HStack(spacing: 8) {
                        ForEach(candidates) { chip($0) }
                    }.padding(.horizontal)
                }.scrollIndicators(.hidden)
            }
        }
    }

    private func chip(_ candidate: SearchCandidate) -> some View {
        SearchChip(title: candidate.token.title, count: candidate.count, symbol: candidate.token.symbol) {
            search.pick(candidate.token)
        }
        .accessibilityLabel("候補：\(candidate.axis.title) \(candidate.token.title)、\(candidate.count.formatted()) 枚")
        .accessibilityIdentifier("searchCandidate")
    }
}

extension SuggestionAxis {
    static let browsed: [Self] = [.person, .place, .keyword, .label]

    var title: String {
        switch self {
        case .person: "人物"
        case .place: "場所"
        case .keyword: "キーワード"
        case .album: "アルバム"
        case .kind: "種類"
        case .label: "場面"
        case .year: "時期"
        }
    }
}

/// The last word is still being typed. The words before it are not.
struct TypedWords {
    let settled: String
    let last: String

    init(_ typed: String) {
        let start = typed.lastIndex(where: \.isWhitespace).map(typed.index(after:)) ?? typed.startIndex
        settled = String(typed[..<start])
        last = String(typed[start...])
    }
}

extension SearchToken {
    /// Nil for a suggestion that does not say what it stands for.
    init?(_ suggestion: SearchSuggestion) {
        let token: Self? = switch suggestion.axis {
        case .keyword: .condition(.keyword(suggestion.text))
        case .place: .place(suggestion.text)
        case .year: .year(suggestion.text)
        case .person: suggestion.person.map {
                .condition(.person(id: $0.id, scope: $0.scope, name: suggestion.text))
            }
        case .album: suggestion.album.map { .album($0, title: suggestion.text) }
        case .kind: suggestion.kind.map { .condition(.kind($0)) }
        case .label: suggestion.label.map { .condition(.label($0)) }
        }
        guard let token else { return nil }
        self = token
    }
}
