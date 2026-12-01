import SuwopShell
import SwiftUI
import UIKit

extension ViewerProgressPreview {
    @MainActor func makeView() throws -> some View {
        let model = try SnapshotLibraryFixture.model()
        guard let key = model.photos.first?.assets.first?.key else {
            throw SuwopError("Viewer progress fixture has no photo")
        }
        phase.publish(to: model, revision: 10001)
        guard model.isBusy else {
            throw SuwopError("Viewer progress fixture did not enter the busy state")
        }
        guard UIImage(systemName: StillProgressStyle.symbol) != nil else {
            throw SuwopError("Viewer progress indicator image is unavailable")
        }
        return PhotoViewer(model: model, key: key)
            .progressViewStyle(StillProgressStyle())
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
        Text(error.localizedDescription)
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
