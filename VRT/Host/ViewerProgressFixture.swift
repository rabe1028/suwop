import SwiftUI

enum ViewerProgressPreview: String, CaseIterable {
    case preparing = "viewer-processing"
    case preparingLargeText = "viewer-processing-large-text"
    case copying = "viewer-processing-long"
    case copyingLargeText = "viewer-processing-long-large-text"

    var largeText: Bool {
        self == .preparingLargeText || self == .copyingLargeText
    }

    var phase: ProcessingFixturePhase {
        switch self {
        case .preparing, .preparingLargeText: .preparing
        case .copying, .copyingLargeText: .copying
        }
    }
}

enum ProcessingFixturePhase {
    case idle, preparing, copying

    var status: String {
        "原本の共有用ファイルを準備中…"
    }

    var progress: String? {
        self == .copying
            ? "Apple Photos の原本を共有する準備中… 1/2。ファイルの取得が完了するまでお待ちください。"
            : nil
    }
}

/// Freeze the indicator for comparisons that exercise layout and progress text.
struct StillProgressStyle: ProgressViewStyle {
    static let symbol = "progress.indicator"

    func makeBody(configuration _: Configuration) -> some View {
        Image(systemName: Self.symbol)
            .font(.system(size: 14))
            .foregroundStyle(.secondary)
    }
}
