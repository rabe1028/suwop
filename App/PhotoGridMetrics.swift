import SuwopShell
import SwiftUI

extension Grouping {
    var title: String {
        switch self {
        case .all: "すべて"
        case .days: "日"
        case .months: "月"
        case .years: "年"
        }
    }

    var showsPhotos: Bool {
        self == .all || self == .days
    }
}

struct PhotoGridMetrics {
    let columns: Int
    let edge: CGFloat

    init(width: CGFloat, density: Int) {
        columns = max(1, density, Int(width / (density == 5 ? 85 : 140)))
        edge = max(1, (width + 2) / CGFloat(columns) - 2)
    }
}
