import Foundation
import Observation
import SuwopShell

/// Asks again each time it is opened, so "去年" stays last year and later photos join.
struct SavedSearch: Hashable, Codable, Identifiable {
    var id = UUID()
    var name: String
    var phrase: SearchPhrase
    var sort = PhotoSort.newest

    var isComplete: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !phrase.isEmpty
    }

    func options(on day: LocalDay) -> BrowserOptions {
        phrase.options(on: day, sort: phrase.sorts.contains(sort) ? sort : .newest)
    }
}

/// Kept with the settings, because the catalog is made anew from the photos when its form changes.
@Observable @MainActor final class SavedSearches {
    /// Holds what was stored, so that a search this version cannot read is written back as it was.
    private struct Entry {
        let stored: Data
        let search: SavedSearch?

        init(stored: Data) {
            self.stored = stored
            search = try? JSONDecoder().decode(SavedSearch.self, from: stored)
        }

        init(_ search: SavedSearch) throws {
            stored = try JSONEncoder().encode(search)
            self.search = search
        }
    }

    static let setting = "savedPhotoSearches"
    static let shared = SavedSearches()
    @ObservationIgnored private let settings: UserDefaults
    private var entries: [Entry]

    init(settings: UserDefaults = .standard) {
        self.settings = settings
        entries = (settings.array(forKey: Self.setting) as? [Data] ?? []).map(Entry.init(stored:))
    }

    var searches: [SavedSearch] {
        entries.compactMap(\.search)
    }

    subscript(id: UUID) -> SavedSearch? {
        searches.first { $0.id == id }
    }

    /// Takes the place of the one it was made from.
    func save(_ search: SavedSearch) {
        guard search.isComplete else { return }
        var search = search
        search.name = search.name.trimmingCharacters(in: .whitespacesAndNewlines)
        search.phrase.text = search.phrase.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let entry = try? Entry(search) else { return }
        if let place = entries.firstIndex(where: { $0.search?.id == search.id }) {
            entries[place] = entry
        } else {
            entries.append(entry)
        }
        write()
    }

    func remove(_ id: UUID) {
        entries.removeAll { $0.search?.id == id }
        write()
    }

    private func write() {
        settings.set(entries.map(\.stored), forKey: Self.setting)
    }
}
