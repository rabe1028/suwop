import SuwopShell
import SwiftUI

struct TileImage: View {
    let photo: PhotoTile
    @ObservedObject var model: LibraryModel
    let selected: Bool
    let selecting: Bool

    var body: some View {
        TileContent(
            photo: photo,
            model: model,
            selected: selected,
            selecting: selecting,
            identifier: model.tileID(photo.preview),
            selectedProof: model.ordinarySelected.descriptor(for: photo.preview.key),
            pairProof: model.ordinaryLivePairImages.descriptor(for: photo.preview.key)
        )
    }
}

struct PhotoPlaceholder: View {
    var body: some View {
        Rectangle().fill(.secondary.opacity(0.15))
    }
}

/// Pass every presentation input by value so unrelated model publications
/// can leave geometry, raster and badge layout intact.
private struct TileContent: View {
    let photo: PhotoTile
    let model: LibraryModel
    let selected: Bool
    let selecting: Bool
    let identifier: String
    let selectedProof: OrdinarySelectedPresentation?
    let pairProof: PairPresentation?
    @Environment(\.protectionSceneID) private var sceneID
    #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
        @Environment(\.vrtThumbnailObservation) private var thumbnailObservation
    #endif
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""
    private var readOnly: Bool {
        selectedProof != nil || pairProof != nil
    }

    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .bottomLeading) {
                PhotoPlaceholder()
                if let proof = selectedProof, let sceneID {
                    OrdinarySelectedRasterView(
                        session: model.ordinarySelected,
                        key: proof.key,
                        sceneID: sceneID,
                        kind: .thumbnail
                    ) { image in
                        platformImage(image).resizable().scaledToFill().frame(
                            width: geometry.size.width, height: geometry.size.height
                        ).clipped()
                    }
                } else if let proof = pairProof, let sceneID {
                    OrdinaryLivePairRasterView(
                        session: model.ordinaryLivePairImages,
                        key: proof.parentKey,
                        sceneID: sceneID,
                        kind: .thumbnail
                    ) { image in
                        platformImage(image).resizable().scaledToFill().frame(
                            width: geometry.size.width,
                            height: geometry.size.height
                        ).clipped()
                            .accessibilityIdentifier("ordinaryLivePairThumbnail")
                    }
                } else if let image, imageIdentifier == model.tileID(photo.preview) {
                    platformImage(image).resizable().scaledToFill().frame(
                        width: geometry.size.width,
                        height: geometry.size.height
                    ).clipped()
                    #if os(macOS)
                        .preference(key: GalleryRasterReady.self, value: true)
                    #endif
                    #if SUWOP_GALLERY_PERFORMANCE
                    .onAppear { GalleryTiles.appeared(String(photo.id)) }
                    #elseif SUWOP_VRT
                    .onAppear { thumbnailObservation?(.raster(String(photo.id), true)) }
                    .onDisappear { thumbnailObservation?(.raster(String(photo.id), false)) }
                    #endif
                } else {
                    Image(systemName: "photo").frame(maxWidth: .infinity, maxHeight: .infinity)
                        .foregroundStyle(.secondary)
                }
                HStack(spacing: 4) {
                    if photo.badges & 1 != 0 {
                        Image(systemName: "heart.fill")
                    }
                    if photo.playback == .live {
                        Image(systemName: "livephoto")
                    } else if photo.playback == .video {
                        Image(systemName: "video.fill")
                    }
                    if photo.badges & 8 != 0 {
                        Text(verbatim: photo.badges & 32 != 0 ? "RAW+JPEG" : "RAW")
                            .bold().lineLimit(1).minimumScaleFactor(0.6).layoutPriority(1)
                    }
                    if readOnly {
                        Text("表示のみ")
                    }
                    Spacer()
                    if photo.presence == .both {
                        Image(systemName: "checkmark.icloud.fill")
                    }
                    if selecting {
                        Image(systemName: selected ? "checkmark.circle.fill" : "circle").font(.title3)
                            .foregroundStyle(selected ? Color.accentColor : .white)
                    }
                }.font(.caption2).foregroundStyle(.white).shadow(color: .black, radius: 2).padding(6)
                if selected {
                    Rectangle().fill(.white.opacity(0.16)).allowsHitTesting(false)
                }
            }.clipped()
        }.aspectRatio(1, contentMode: .fit)
            .contentShape(Rectangle())
        #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
                thumbnailObservation?(.tileFrame(String(photo.id), frame))
            }
            .onDisappear { thumbnailObservation?(.tileRemoved(String(photo.id))) }
        #endif
            .task(id: identifier) {
                image = nil
                guard !readOnly, identifier == model.tileID(photo.preview) else { return }
                let loaded = try? await model.thumbnail(photo.preview)
                if !Task.isCancelled, identifier == model.tileID(photo.preview) {
                    imageIdentifier = identifier
                    image = loaded
                }
            }
    }
}
