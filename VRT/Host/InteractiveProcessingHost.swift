import SuwopShell
import SwiftUI

/// Synthetic progress snapshots only; no write operation is sent to either provider.
@MainActor struct InteractiveProcessingHost: View {
    @State private var fixture: ImmichArchivePhotoFixture?
    @State private var model: LibraryModel?

    var body: some View {
        VStack(spacing: 0) {
            if let model, let key = model.photos.first?.assets.first?.key {
                Button("検証を完了") {
                    ProcessingFixturePhase.idle.publish(to: model, revision: 10002)
                }
                .accessibilityIdentifier("finishProcessingFixture")
                PhotoViewer(model: model, key: key)
            }
        }
        .environment(\.dynamicTypeSize, CommandLine.arguments.contains("--large-text") ? .accessibility3 : .large)
        .task {
            do {
                let created = try ImmichArchivePhotoFixture()
                let started = try await created.start()
                ProcessingFixturePhase.copying.publish(to: started, revision: 10001)
                model = started
                fixture = created
            } catch { print("PROCESSING_FIXTURE_FAILED: \(error)") }
        }
    }
}

extension ProcessingFixturePhase {
    @MainActor func publish(to model: LibraryModel, revision: UInt64) {
        guard var view = model.view else { return }
        view.busy = self != .idle
        view.status = status
        // Synthetic snapshot revisions must exceed the fixture's initialization revisions.
        model.publish(RuntimeSnapshot(revision: revision, view: view))
        model.progress.value = progress
    }
}
