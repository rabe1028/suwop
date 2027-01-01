import SuwopShell
import SwiftUI

enum Pin: Codable, Hashable {
    case album(AlbumKey)
    case person(PersonKey)
    case kind(PhotoFilter)
}

/// Names and photos are not kept here, because they can be hidden after somebody pinned them.
struct Pins: Equatable {
    static let storageKey = "collectionPins"
    static let most = 50

    private(set) var items: [Pin] = []

    var isFull: Bool {
        items.count >= Self.most
    }

    func contains(_ pin: Pin) -> Bool {
        items.contains(pin)
    }

    mutating func add(_ pin: Pin) {
        guard !contains(pin), !isFull else { return }
        items.append(pin)
    }

    mutating func remove(_ gone: Set<Pin>) {
        items.removeAll(where: gone.contains)
    }

    mutating func removeAll() {
        items = []
    }

    /// The others keep their places.
    mutating func reorder(_ shown: [Pin]) {
        let moved = Set(shown)
        var next = shown.makeIterator()
        items = items.map { moved.contains($0) ? next.next() ?? $0 : $0 }
    }
}

/// Pins that this version does not know are left out, and the others stay.
extension Pins: RawRepresentable {
    private struct Entry: Decodable {
        let pin: Pin?

        init(from decoder: any Decoder) throws {
            pin = try? Pin(from: decoder)
        }
    }

    init?(rawValue: String) {
        guard let saved = try? JSONDecoder().decode([Entry].self, from: Data(rawValue.utf8)) else { return nil }
        for pin in saved.compactMap(\.pin) {
            add(pin)
        }
    }

    var rawValue: String {
        items.settingText ?? "[]"
    }
}

/// What the catalog says about the pins now.
struct PinnedItems {
    private(set) var albums: [AlbumKey: AlbumSummary] = [:]
    private(set) var people: [PersonKey: PersonSummary] = [:]
    private(set) var gone: Set<Pin> = []

    static func read(_ query: LibraryQuery, _ pins: Pins) async throws -> Self {
        var read = Self()
        var albums: [AlbumKey] = []
        var people: [PersonKey] = []
        for pin in pins.items {
            switch pin {
            case let .album(key): albums.append(key)
            case let .person(key): people.append(key)
            case .kind: break
            }
        }
        if !albums.isEmpty {
            for pin in try await query.pinnedAlbums(.init(keys: albums)) {
                read.albums[pin.key] = pin.album
                if pin.gone {
                    read.gone.insert(.album(pin.key))
                }
            }
        }
        if !people.isEmpty {
            for person in try await query.people(.init(keys: people, limit: Int64(people.count))) {
                read.people[person.key] = person
            }
        }
        return read
    }
}

extension View {
    func pinnable(_ pin: Pin, isEmpty: Bool = false) -> some View {
        modifier(Pinnable(pin: pin, isEmpty: isEmpty))
    }
}

private struct Pinnable: ViewModifier {
    let pin: Pin
    let isEmpty: Bool
    @AppStorage(Pins.storageKey) private var pins = Pins()

    func body(content: Content) -> some View {
        content.contextMenu {
            if pins.contains(pin) {
                Button("ピン留めを外す", systemImage: "pin.slash") { pins.remove([pin]) }
            } else if !isEmpty {
                Button("ピン留め", systemImage: "pin") { pins.add(pin) }.disabled(pins.isFull)
            }
        }
    }
}
