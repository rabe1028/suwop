import SuwopShell
import SwiftUI

/// Synthetic progress snapshots only; no write operation is sent to either provider.
@MainActor struct InteractiveProcessingHost: View {
    @State private var fixture: ImmichArchivePhotoFixture?
    @State private var key: AssetKey?
    @State private var model: LibraryModel?

    var body: some View {
        VStack(spacing: 0) {
            if let model, let key {
                Button("検証を完了") {
                    do {
                        try ProcessingFixturePhase.idle.publish(to: model, revision: 10002)
                    } catch { print("PROCESSING_FIXTURE_FAILED: \(error.userFacingMessage)") }
                }
                .accessibilityIdentifier("finishProcessingFixture")
                PhotoViewer(model: model, key: key)
            }
        }
        .environment(\.dynamicTypeSize, VRTLaunch.arguments.contains("--large-text") ? .accessibility3 : .large)
        .task {
            do {
                let created = try ImmichArchivePhotoFixture()
                let started = try await created.start()
                try ProcessingFixturePhase.copying.publish(to: started, revision: 10001)
                key = try await started.fixtureTile().preview.key
                model = started
                fixture = created
            } catch { print("PROCESSING_FIXTURE_FAILED: \(error.userFacingMessage)") }
        }
    }
}

enum ProcessingFixturePhase {
    case idle, preparing, copying

    @MainActor func publish(to model: LibraryModel, revision: UInt64) throws {
        guard var view = model.view else { return }
        view.busy = self != .idle
        view.status = "原本の共有用ファイルを準備中…"
        // Synthetic snapshot revisions must exceed the fixture's initialization revisions.
        model.publish(RuntimeSnapshot(revision: revision, view: view))
        model.progress.value = self == .copying
            ? "Apple Photos の原本を共有する準備中… 1/2。ファイルの取得が完了するまでお待ちください。"
            : nil
    }
}
