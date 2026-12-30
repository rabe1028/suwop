import SwiftUI

/// How a photo fills its square place in a grid.
enum PhotoFraming: String, CaseIterable {
    static let setting = "galleryFraming"

    case square
    case whole

    static var current: Self {
        UserDefaults.standard.string(forKey: setting).flatMap(Self.init) ?? .square
    }

    var title: String {
        switch self {
        case .square: "正方形に切り抜く"
        case .whole: "写真全体を表示"
        }
    }

    var contentMode: ContentMode {
        switch self {
        case .square: .fill
        case .whole: .fit
        }
    }

    var other: Self {
        switch self {
        case .square: .whole
        case .whole: .square
        }
    }
}

extension View {
    /// The space beside a whole photo can be white, where a white symbol cannot be read.
    @ViewBuilder func tileBadge(_ framing: PhotoFraming) -> some View {
        switch framing {
        case .square: self
        case .whole: padding(3).background(.black.opacity(0.5), in: .capsule)
        }
    }
}
