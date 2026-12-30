import SuwopShell
import SwiftUI

extension Grouping {
    static let timeline: [Self] = [.years, .months, .days, .all]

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

struct PhotoGridMetrics: Equatable {
    static let spacing: CGFloat = 2
    static let densities = [2, 3, 5]
    let columns: Int
    let edge: CGFloat

    init(width: CGFloat, density: Int) {
        let target: CGFloat = switch density {
        case ...2: 200
        case 3: 140
        default: 85
        }
        columns = max(1, density, Int(width / target))
        edge = max(1, (width + Self.spacing) / CGFloat(columns) - Self.spacing)
    }

    var stride: CGFloat {
        edge + Self.spacing
    }

    func rows(filling height: CGFloat) -> Int {
        max(1, Int((height / stride).rounded(.up)))
    }

    /// Rows count from one. Whatever is above the photos is in none of them.
    func row(at y: CGFloat) -> Int {
        1 + Int((y / stride).rounded(.down))
    }

    func column(at x: CGFloat) -> Int {
        min(columns - 1, max(0, Int(x / stride)))
    }

    static func density(from density: Int, magnified ratio: CGFloat) -> Int? {
        guard let place = densities.firstIndex(of: density) else { return densities.first { $0 >= density } }
        let next = ratio > 1.3 ? place - 1 : ratio < 1 / 1.3 ? place + 1 : place
        return next != place && densities.indices.contains(next) ? densities[next] : nil
    }
}

struct PhotoGridScreen: Equatable {
    let metrics: PhotoGridMetrics
    let height: CGFloat
    let top: CGFloat
    let bottom: CGFloat

    init(_ geometry: GeometryProxy, density: Int) {
        metrics = PhotoGridMetrics(width: geometry.size.width, density: density)
        height = geometry.size.height
        top = geometry.safeAreaInsets.top
        bottom = geometry.safeAreaInsets.bottom
    }

    var full: CGFloat {
        top + height + bottom
    }
}
