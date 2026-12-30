import SuwopShell
import SwiftUI

struct LibraryBar: View {
    let model: LibraryModel
    let selecting: Bool

    var body: some View {
        VStack(spacing: 8) {
            LibraryActivity(model: model)
            if selecting {
                GallerySelectionBar(model: model)
            }
        }
    }
}

struct LibraryActivity: View {
    @ObservedObject var model: LibraryModel
    @State private var showsProgress = false

    var body: some View {
        ZStack {
            if showsProgress, model.isBusy {
                HStack(spacing: 12) {
                    ProgressView().controlSize(.small)
                    LibraryProgressText(progress: model.progress, fallback: model.view?.status ?? "")
                        .font(.caption).lineLimit(2)
                    Button("停止") { model.stop() }.font(.caption.bold())
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
                .glassEffect()
            }
        }
        // Busy actions are disabled immediately. Fast writes finish before the feedback would appear.
        .task(id: model.isBusy) {
            showsProgress = false
            guard model.isBusy else { return }
            try? await Task.sleep(for: .milliseconds(150))
            if !Task.isCancelled, model.isBusy {
                showsProgress = true
            }
        }
    }
}
