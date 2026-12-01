import SwiftUI

/// Busy feedback is overlaid on the photo, never inserted into toolbar layout.
struct PhotoOperationStatus: View {
    @ObservedObject var model: LibraryModel

    var body: some View {
        PhotoOperationStatusContent(
            progress: model.progress,
            fallback: model.view?.status ?? "操作を準備中…",
            stop: { model.stop() }
        )
    }
}
