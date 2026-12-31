import Foundation
import SuwopShell

/// The rating and keywords that one storage keeps for all copies it holds of a photo.
struct PhotoLabels: Equatable {
    /// Nil while a copy is unread, and when the copies differ.
    var rating: Int?
    var ratingsVary = false
    /// The words of every copy. Nil while a copy is unread.
    var keywords: [String]?
    var keywordsVary = false

    var isKnown: Bool {
        rating != nil || ratingsVary || keywords != nil
    }

    init(copies: [AssetMetadata?]) {
        let ratings = copies.map { $0?.rating }
        if !copies.isEmpty, !ratings.contains(nil) {
            ratingsVary = Set(ratings).count > 1
            rating = ratingsVary ? nil : ratings.first?.map { Int($0) }
        }
        let words = copies.map { $0?.keywords }
        if !copies.isEmpty, !words.contains(nil) {
            let distinct = words.map { Set($0 ?? []) }
            keywordsVary = Set(distinct).count > 1
            keywords = distinct.reduce(into: Set<String>()) { $0.formUnion($1) }
                .sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        }
    }
}

extension SuwopShell.PhotoInfo {
    func labels(of target: MetadataTarget) -> PhotoLabels {
        PhotoLabels(copies: target.keys.map { key in copies.first { $0.key == key }?.metadata })
    }
}

/// Collects words to add and remove, so that saving never replaces the whole list.
struct KeywordDraft: Equatable {
    private(set) var saved: [String]
    private var added: [String] = []
    private var removed: Set<String> = []

    init(saved: [String]) {
        self.saved = saved
    }

    var words: [String] {
        saved.filter { !removed.contains($0) } + added
    }

    var change: MetadataEditKeywordsData? {
        added.isEmpty && removed.isEmpty ? nil : .init(add: added, remove: removed.sorted())
    }

    mutating func add(_ text: String) {
        for piece in text.split(whereSeparator: { "、,\n".contains($0) }) {
            let word = piece.trimmingCharacters(in: .whitespaces)
            if word.isEmpty || removed.remove(word) != nil || words.contains(word) {
                continue
            }
            added.append(word)
        }
    }

    mutating func remove(_ word: String) {
        if let index = added.firstIndex(of: word) {
            added.remove(at: index)
        } else {
            removed.insert(word)
        }
    }

    mutating func follow(_ next: [String]) {
        saved = next
        added.removeAll(where: next.contains)
        removed.formIntersection(next)
    }
}
