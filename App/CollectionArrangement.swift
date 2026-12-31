import SwiftUI

enum CollectionSection: String, CaseIterable, Codable {
    case pins, days, albums, people, savedSearches, memories, trips, map, kinds, recents, tools

    var title: String {
        switch self {
        case .pins: "ピン留め"
        case .days: MomentKind.days.title
        case .albums: "アルバム"
        case .people: "人物"
        case .savedSearches: "保存した検索"
        case .memories: MomentKind.memories.title
        case .trips: MomentKind.trips.title
        case .map: "地図"
        case .kinds: "種類"
        case .recents: "最近表示した項目"
        case .tools: "整理"
        }
    }

    var moments: MomentKind? {
        switch self {
        case .days: .days
        case .memories: .memories
        case .trips: .trips
        default: nil
        }
    }
}

struct CollectionArrangement: Equatable {
    static let storageKey = "collectionArrangement"

    private(set) var order = CollectionSection.allCases
    private(set) var hidden: Set<CollectionSection> = []

    var shown: [CollectionSection] {
        order.filter { !hidden.contains($0) }
    }

    mutating func show(_ section: CollectionSection, _ isShown: Bool) {
        if isShown {
            hidden.remove(section)
        } else {
            hidden.insert(section)
        }
    }

    mutating func move(from source: IndexSet, to destination: Int) {
        order.move(fromOffsets: source, toOffset: destination)
    }

    func canMove(_ section: CollectionSection, by step: Int) -> Bool {
        order.firstIndex(of: section).map { order.indices.contains($0 + step) } ?? false
    }

    mutating func move(_ section: CollectionSection, by step: Int) {
        guard canMove(section, by: step), let index = order.firstIndex(of: section) else { return }
        order.swapAt(index, index + step)
    }
}

extension Encodable {
    /// Settings are compared by their text, and the encoder does not keep the order of keys by itself.
    var settingText: String? {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        return (try? encoder.encode(self)).flatMap { String(data: $0, encoding: .utf8) }
    }
}

/// A saved arrangement can name sections that no longer exist and lack those that were added since.
extension CollectionArrangement: RawRepresentable {
    private struct Saved: Codable {
        var order: [String]
        var hidden: [String]
    }

    init?(rawValue: String) {
        guard let saved = try? JSONDecoder().decode(Saved.self, from: Data(rawValue.utf8)) else { return nil }
        var known: [CollectionSection] = []
        for section in saved.order.compactMap(CollectionSection.init) where !known.contains(section) {
            known.append(section)
        }
        for (place, section) in CollectionSection.allCases.enumerated() where !known.contains(section) {
            let before = CollectionSection.allCases[..<place].last { known.contains($0) }
            known.insert(section, at: before.flatMap(known.firstIndex).map { $0 + 1 } ?? 0)
        }
        order = known
        hidden = Set(saved.hidden.compactMap(CollectionSection.init))
    }

    var rawValue: String {
        let saved = Saved(order: order.map(\.rawValue), hidden: hidden.map(\.rawValue).sorted())
        return saved.settingText ?? ""
    }
}

struct CollectionArrangementEditor: View {
    @Binding var arrangement: CollectionArrangement
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(arrangement.order, id: \.self, content: row)
                        .onMove { arrangement.move(from: $0, to: $1) }
                } footer: {
                    Text("表示する項目と順序を選びます。この端末だけに保存します。「最近表示した項目」は、隠している間は記録しません。")
                }
                Button("初期設定に戻す") { arrangement = CollectionArrangement() }
                    .disabled(arrangement == CollectionArrangement())
                    .accessibilityIdentifier("resetCollectionArrangement")
            }
            #if os(iOS)
            .environment(\.editMode, .constant(.active))
            #endif
            .navigationTitle("コレクションの表示")
            .inlineTitle()
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("完了") { dismiss() } }
            }
        }
        #if os(macOS)
        .frame(minWidth: 380, minHeight: 440)
        #endif
    }

    private func row(_ section: CollectionSection) -> some View {
        Toggle(section.title, isOn: Binding(
            get: { !arrangement.hidden.contains(section) },
            set: { arrangement.show(section, $0) }
        ))
        .accessibilityIdentifier("showsCollection-\(section.rawValue)")
        .accessibilityActions {
            if arrangement.canMove(section, by: -1) {
                Button("上へ移動") { arrangement.move(section, by: -1) }
            }
            if arrangement.canMove(section, by: 1) {
                Button("下へ移動") { arrangement.move(section, by: 1) }
            }
        }
    }
}
