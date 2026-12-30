import SuwopShell
import SwiftUI

struct ViewerPhotoPage: View {
    @ObservedObject var model: LibraryModel
    let photos: ViewerPhotos
    let tile: PhotoTile
    let sceneID: String
    let tapped: @MainActor () -> Void
    let zoomed: @MainActor (Bool) -> Void
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""
    @State private var failure: String?
    @State private var retry = UUID()

    private var isShown: Bool {
        photos.shown?.id == tile.id
    }

    private var photo: UnifiedPhoto? {
        guard let detail = model.details[photos], detail.id == tile.id else { return nil }
        return detail.photo
    }

    /// The copy that the actions apply to. It must be the one on screen.
    private var source: PreviewChoice? {
        photo.flatMap(model.displayedSource)
    }

    private var key: AssetKey {
        source?.key ?? tile.preview.key
    }

    private var identifier: String {
        if let photo, let source, source.key != tile.preview.key {
            return model.previewIdentifier(photo)
        }
        return model.tileID(tile.preview)
    }

    private var isReadOnly: Bool {
        model.isReadOnly(key)
    }

    var body: some View {
        ZStack {
            Color.clear.contentShape(.rect).onTapGesture(perform: tapped)
            if let proof = model.ordinarySelected.descriptor(for: key) {
                if isShown {
                    OrdinarySelectedRasterView(
                        session: model.ordinarySelected, key: proof.key, sceneID: sceneID, kind: .preview
                    ) { picture($0, identifier: "ordinarySelectedPreview") }
                }
            } else if let proof = model.ordinaryLivePairImages.descriptor(for: key) {
                if isShown {
                    OrdinaryLivePairRasterView(
                        session: model.ordinaryLivePairImages, key: proof.parentKey, sceneID: sceneID, kind: .preview
                    ) { picture($0, identifier: "ordinaryLivePairPreview") }
                }
            } else if let failure {
                ContentUnavailableView {
                    Label("写真を読み込めません", systemImage: "exclamationmark.triangle")
                } description: { Text(failure) } actions: { Button("再試行") { retry = UUID() } }
            } else if let image, imageIdentifier == identifier {
                picture(image, identifier: isShown ? "photoPreview" : "")
            } else if let placeholder {
                platformImage(placeholder).resizable().scaledToFit()
                    .accessibilityLabel("写真を読み込み中…").allowsHitTesting(false)
            } else {
                ProgressView("写真を読み込み中…").allowsHitTesting(false)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .foregroundStyle(.white)
        .task(id: "\(identifier)|\(isReadOnly)|\(retry)") { await load() }
        .onChange(of: source?.cacheId) { previous, _ in
            if previous != nil {
                retry = UUID()
            }
        }
    }

    private var placeholder: PlatformImage? {
        guard key == tile.preview.key else { return nil }
        return model.cachedImage(key, model.tileID(tile.preview) as NSString, model.thumbnails)
    }

    private func picture(_ image: PlatformImage, identifier: String) -> some View {
        ZoomableImage(
            image: image,
            label: source?.name ?? "写真",
            identifier: identifier,
            tapped: tapped,
            zoomed: report
        )
        .onDisappear { report(false) }
    }

    private func report(_ enlarged: Bool) {
        if isShown {
            zoomed(enlarged)
        }
    }

    private func load() async {
        let identifier = identifier
        failure = nil
        guard !isReadOnly else {
            image = nil
            return
        }
        do {
            let loaded = if key == tile.preview.key {
                try await model.preview(tile.preview)
            } else if let photo {
                try await model.preview(photo)
            } else {
                throw CancellationError()
            }
            try Task.checkCancellation()
            guard identifier == self.identifier else { throw CancellationError() }
            imageIdentifier = identifier
            image = loaded
        } catch {
            guard !Task.isCancelled, identifier == self.identifier else { return }
            // Moving to another photo cancels silently. A request that is still current
            // but no longer authorized must not leave an endless spinner.
            image = nil
            failure = (error is CancellationError ? PreviewLoadError.accessChanged : error).userFacingMessage
        }
    }
}
