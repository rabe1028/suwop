import SuwopShell
import SwiftUI

/// The choices of photos that every list offers in its menu.
@MainActor struct ConditionEntries {
    let counts: KindCounts
    @Binding var conditions: [PhotoCondition]

    func states(_ states: [PhotoCondition]) -> [MenuEntry] {
        states.map { toggle($0, title: $0.title) }
    }

    var kinds: [MenuEntry] {
        let offered = counts.offered(with: conditions.kinds)
        let others = offered.filter { !MediaKind.basic.contains($0.kind) }
        return offered.filter { MediaKind.basic.contains($0.kind) }.map(kind)
            + (others.isEmpty ? [] : [.menu("そのほかの種類", symbol: "square.grid.2x2", others.map(kind))])
    }

    var ratings: MenuEntry {
        .menu(
            "評価",
            symbol: "star",
            [.choice("指定なし", nil, in: $conditions.rating)]
                + PhotoCondition.ratings.map { .choice($0.title, $0, in: $conditions.rating) }
        )
    }

    private func kind(_ offered: MediaKindCount) -> MenuEntry {
        toggle(.kind(offered.kind), title: "\(offered.kind.title)（\(offered.count.formatted())）")
    }

    private func toggle(_ condition: PhotoCondition, title: String) -> MenuEntry {
        .choice(title, symbol: condition.symbol, selected: conditions.contains(condition)) {
            conditions[contains: condition].toggle()
        }
    }
}
