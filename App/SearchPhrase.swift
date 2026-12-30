import Foundation
import SuwopShell

/// Something chosen in the search field, next to the words typed there.
enum SearchToken: Hashable, Codable, Identifiable {
    case condition(PhotoCondition)
    case album(AlbumKey, title: String)
    case place(String)
    case year(String)

    var id: Self {
        self
    }

    var title: String {
        switch self {
        case let .condition(condition): condition.title
        case let .album(_, title): title
        case let .place(name): name
        case let .year(year): year
        }
    }

    var symbol: String {
        switch self {
        case let .condition(condition): condition.symbol
        case .album: "rectangle.stack"
        case .place: "mappin.and.ellipse"
        case .year: "calendar"
        }
    }
}

private extension SearchToken {
    var condition: PhotoCondition? {
        if case let .condition(condition) = self {
            return condition
        }
        return nil
    }

    var album: AlbumKey? {
        if case let .album(key, _) = self {
            return key
        }
        return nil
    }

    var words: String? {
        switch self {
        case let .place(words), let .year(words): words
        case .condition, .album: nil
        }
    }
}

struct SearchPhrase: Hashable, Codable {
    var text = ""
    var tokens: [SearchToken] = []

    var isEmpty: Bool {
        text.isEmpty && tokens.isEmpty
    }

    var title: String {
        Self.joined(tokens.map(\.title) + [text])
    }

    private var album: AlbumKey? {
        tokens.lazy.compactMap(\.album).first
    }

    var conditions: [PhotoCondition] {
        get { tokens.compactMap(\.condition) }
        set {
            tokens.removeAll { $0.condition.map { !newValue.contains($0) } ?? false }
            newValue.forEach { add(.condition($0)) }
        }
    }

    /// The photos of an album are ordered by the album or by their date.
    var sorts: [PhotoSort] {
        album == nil ? PhotoSort.offered : [.newest, .oldest]
    }

    /// Photos come from one album and have one rating, so another takes the place of the first.
    mutating func add(_ token: SearchToken) {
        guard !tokens.contains(token) else { return }
        tokens.removeAll { earlier in
            (earlier.album != nil && token.album != nil)
                || (earlier.condition?.isRating == true && token.condition?.isRating == true)
        }
        tokens.append(token)
    }

    func options(on day: LocalDay, sort: PhotoSort) -> BrowserOptions {
        BrowserOptions(
            albumOrder: album.map { _ in sort == .oldest ? .oldest : .newest },
            conditions: PhotoConditions(conditions),
            filter: .all,
            query: Self.joined(tokens.compactMap(\.words) + [text]),
            referenceDay: day.number,
            sort: sort,
            source: album.map { .album($0) },
            timeZone: day.zone
        )
    }

    private static func joined(_ parts: [String]) -> String {
        parts.filter { !$0.isEmpty }.joined(separator: " ")
    }
}

struct RecentSearches {
    static let setting = "recentSearchPhrases"
    static let formerSetting = "recentPhotoSearches"
    private static let most = 8
    private let settings: UserDefaults
    private(set) var phrases: [SearchPhrase]

    init(settings: UserDefaults = .standard) {
        self.settings = settings
        phrases = settings.data(forKey: Self.setting)
            .flatMap { try? JSONDecoder().decode([SearchPhrase].self, from: $0) }
            ?? (settings.stringArray(forKey: Self.formerSetting) ?? []).map { SearchPhrase(text: $0) }
    }

    mutating func add(_ phrase: SearchPhrase) {
        guard !phrase.isEmpty else { return }
        save([phrase] + phrases.filter { $0 != phrase })
    }

    mutating func removeAll() {
        save([])
    }

    private mutating func save(_ next: [SearchPhrase]) {
        phrases = Array(next.prefix(Self.most))
        settings.set(try? JSONEncoder().encode(phrases), forKey: Self.setting)
        settings.removeObject(forKey: Self.formerSetting)
    }
}
