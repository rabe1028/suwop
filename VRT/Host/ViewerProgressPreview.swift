import SuwopShell
import SwiftUI
import UIKit

enum ViewerProgressPreview: String, CaseIterable {
    case preparing = "viewer-processing"
    case preparingLargeText = "viewer-processing-large-text"
    case copying = "viewer-processing-long"
    case copyingLargeText = "viewer-processing-long-large-text"

    var largeText: Bool {
        self == .preparingLargeText || self == .copyingLargeText
    }

    private var phase: ProcessingFixturePhase {
        switch self {
        case .preparing, .preparingLargeText: .preparing
        case .copying, .copyingLargeText: .copying
        }
    }

    @MainActor func makeView() throws -> some View {
        let model = try SnapshotLibraryFixture.model()
        try phase.publish(to: model, revision: 10001)
        guard model.isBusy else {
            throw SuwopError("Viewer progress fixture did not enter the busy state")
        }
        guard UIImage(systemName: StillProgressStyle.symbol) != nil else {
            throw SuwopError("Viewer progress indicator image is unavailable")
        }
        return ProcessingViewer(model: model)
            .progressViewStyle(StillProgressStyle())
    }
}

private struct ProcessingViewer: View {
    @ObservedObject var model: LibraryModel
    @State private var key: AssetKey?

    var body: some View {
        Group {
            if let key {
                PhotoViewer(model: model, key: key)
            } else {
                ProgressView()
            }
        }.task {
            do { key = try await model.fixtureTile().preview.key } catch { model.errorMessage = error.userFacingMessage
            }
        }
    }
}

/// Freeze the indicator for comparisons that exercise layout and progress text.
private struct StillProgressStyle: ProgressViewStyle {
    static let symbol = "progress.indicator"

    func makeBody(configuration _: Configuration) -> some View {
        Image(systemName: Self.symbol)
            .font(.system(size: 14))
            .foregroundStyle(.secondary)
    }
}

@MainActor @ViewBuilder private func viewerProgressCanvas(_ variant: ViewerProgressPreview) -> some View {
    switch Result(catching: { try variant.makeView() }) {
    case let .success(view):
        view
            .preferredColorScheme(.light)
            .environment(\.locale, Locale(identifier: "ja_JP"))
            .environment(\.timeZone, .gmt)
            .environment(\.calendar, Calendar(identifier: .gregorian))
            .environment(\.dynamicTypeSize, variant.largeText ? .accessibility3 : .large)
    case let .failure(error):
        Text(error.userFacingMessage)
    }
}

#Preview("Preparing") {
    viewerProgressCanvas(.preparing)
}

#Preview("Preparing, AX3") {
    viewerProgressCanvas(.preparingLargeText)
}

#Preview("Copying") {
    viewerProgressCanvas(.copying)
}

#Preview("Copying, AX3") {
    viewerProgressCanvas(.copyingLargeText)
}
