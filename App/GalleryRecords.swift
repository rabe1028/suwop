import SuwopShell
import SwiftUI

enum GallerySheet: String, Identifiable {
    case sharedIndex, importFiles, importHistory, protected, immichLocked, immichArchive, liveReads

    var id: Self {
        self
    }
}

struct GallerySheetContent: View {
    @ObservedObject var model: LibraryModel
    let sheet: GallerySheet
    let sceneID: String
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        content.libraryErrorAlert(model)
    }

    @ViewBuilder private var content: some View {
        switch sheet {
        case .sharedIndex: SharedIndexView(model: model)
        case .importFiles: importFiles
        case .importHistory: importHistory
        case .protected: ProtectedPhotosView(session: model.protection, sceneID: sceneID)
        case .immichLocked: ImmichLockedPhotosView(session: model.immichLocked, sceneID: sceneID)
        case .immichArchive: ImmichArchiveViewScreen(session: model.immichArchive, sceneID: sceneID)
        case .liveReads: liveReads
        }
    }

    private var importFiles: some View {
        ExternalImportView(stage: { urls, operation in
            try await model.stageExternalImport(urls, operation: operation)
        }, discard: { operation in
            await model.discardUnsubmittedImport(operation)
        }, submit: { operation, destination, items in
            model.importExternalFiles(operation: operation, destination: destination, items: items)
        })
    }

    private var importHistory: some View {
        NavigationStack {
            ImportHistoryView(
                records: model.importHistory,
                notices: model.view?.importNotices ?? [],
                inspect: { model.inspectImport(id: $0) }
            )
            .safeAreaInset(edge: .bottom) { HistoryNavigation(model: model, family: .import) }
            .task(id: model.catalogSeq) {
                await model.readHistory(.import)
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
        }
    }

    private var liveReads: some View {
        NavigationStack {
            List {
                LivePlacementCleanupPanel(cleanup: model.view?.livePlacementCleanup) {
                    model.immichLocked.retryLivePlacementCleanup(captureID: $0)
                }
                OrdinaryLivePairImageCleanupPanel(session: model.ordinaryLivePairImages)
                OrdinaryLiveReadPanel(
                    ordinary: model.view?.ordinaryLiveActions ?? [],
                    progress: model.view?.ordinaryLiveProgress,
                    discover: { model.immichLocked.discoverOrdinaryLivePairs() },
                    cancel: { model.immichLocked.cancelOrdinaryLivePair(requestID: $0) },
                    refresh: { model.immichLocked.ordinaryLivePair(type: "refreshOrdinaryLivePair", parent: $0) },
                    play: { model.immichLocked.ordinaryLivePair(type: "playOrdinaryLivePair", parent: $0) },
                    cleanup: { model.immichLocked.cleanupOrdinaryLivePair(requestID: $0) }
                )
            }.navigationTitle("Live Photo の通常再生")
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } } }
        }
    }
}
