import SuwopShell
import SwiftUI

/// Every choice of photos in one place. The photos behind it follow at once.
struct PhotoConditionsView<Display: View>: View {
    @ObservedObject var model: LibraryModel
    let spec: BrowserOptions
    let total: Int64?
    @Binding var conditions: [PhotoCondition]
    var offersWithoutAlbum = true
    let isFiltered: Bool
    let clear: () -> Void
    @ViewBuilder let display: () -> Display
    @State private var counts = KindCounts()
    @Environment(\.dismiss) private var dismiss

    private var states: [PhotoCondition] {
        [.favorite, .edited] + (offersWithoutAlbum ? [.withoutAlbum] : [])
    }

    private var kinds: [MediaKindCount] {
        counts.offered(with: conditions.kinds)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    ForEach(states, id: \.self) { state in
                        Toggle(isOn: $conditions[contains: state]) { Label(state.title, systemImage: state.symbol) }
                    }
                    Picker(selection: $conditions.rating) {
                        Text("指定なし").tag(PhotoCondition?.none)
                        ForEach(PhotoCondition.ratings, id: \.self) { Text($0.title).tag(Optional($0)) }
                    } label: { Label("評価", systemImage: "star") }
                }
                if !kinds.isEmpty {
                    kindChoices
                }
                KeywordChoices(model: model, spec: spec, conditions: $conditions)
                display()
            }
            .formStyle(.grouped)
            .navigationTitle("表示する写真").inlineTitle()
            .navigationSubtitle(total.map { "\($0.formatted()) 枚" } ?? "")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("すべて解除", action: clear).disabled(!isFiltered)
                        .accessibilityIdentifier("clearAllConditions")
                }
                ToolbarItem(placement: .confirmationAction) { Button("完了") { dismiss() } }
            }
        }
        .modifier(KindCounting(model: model, counts: counts, spec: spec))
        .presentationDetents([.medium, .large])
        #if os(macOS)
            .frame(minWidth: 400, minHeight: 520)
        #endif
    }

    private var kindChoices: some View {
        Section {
            ForEach(kinds, id: \.kind) { offered in
                ChoiceRow(
                    title: offered.kind.title,
                    symbol: offered.kind.symbol,
                    count: offered.count,
                    isOn: $conditions[contains: .kind(offered.kind)]
                )
            }
        } header: { Text("種類") } footer: { Text("複数選ぶと、どれかに当てはまる写真を表示します。") }
    }
}

struct ChoiceRow: View {
    let title: String
    let symbol: String
    let count: Int64?
    @Binding var isOn: Bool

    var body: some View {
        Button { isOn.toggle() } label: {
            HStack {
                Label(title, systemImage: symbol).foregroundStyle(.primary)
                Spacer()
                if let count {
                    Text(count.formatted()).foregroundStyle(.secondary).monospacedDigit()
                }
                Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint).opacity(isOn ? 1 : 0)
                    .accessibilityHidden(true)
            }.contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}
