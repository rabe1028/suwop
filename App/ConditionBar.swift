import SwiftUI

struct ConditionChip: Identifiable {
    let id: String
    let title: String
    let symbol: String
    let remove: () -> Void

    static func chips(of conditions: Binding<[PhotoCondition]>) -> [Self] {
        conditions.wrappedValue.map { condition in
            Self(id: "\(condition)", title: condition.title, symbol: condition.symbol) {
                conditions.wrappedValue[contains: condition] = false
            }
        }
    }
}

/// Tells which photos are on screen, and brings the others back.
struct ConditionBar: View {
    let chips: [ConditionChip]
    let clear: () -> Void
    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        HStack(spacing: 8) {
            ScrollView(.horizontal) {
                HStack(spacing: 8) { ForEach(chips, content: button) }
            }
            .scrollIndicators(.hidden)
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            clearing
        }
        .font(.subheadline)
        .padding(.horizontal).padding(.vertical, 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("表示中の条件")
        .accessibilityIdentifier("activeConditions")
    }

    private func button(_ chip: ConditionChip) -> some View {
        Button(action: chip.remove) {
            HStack(spacing: 6) {
                Image(systemName: chip.symbol)
                Text(chip.title).lineLimit(1)
                Image(systemName: "xmark").font(.caption.bold()).foregroundStyle(.secondary)
            }
        }
        .buttonStyle(.glass)
        .accessibilityLabel("\(chip.title)の条件を外す")
        .accessibilityIdentifier("condition-\(chip.id)")
    }

    @ViewBuilder private var clearing: some View {
        let button = Button("すべて解除", systemImage: "xmark.circle.fill", action: clear)
            .buttonStyle(.glass)
            .accessibilityIdentifier("clearConditions")
        if textSize.isAccessibilitySize {
            button.labelStyle(.iconOnly)
        } else {
            button.labelStyle(.titleOnly).fixedSize()
        }
    }
}
