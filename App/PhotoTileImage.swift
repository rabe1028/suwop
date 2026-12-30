import SuwopShell
import SwiftUI

struct PhotoTileButton: View {
    let model: LibraryModel
    let tile: PhotoTile
    let framing: PhotoFraming
    let selected: Bool
    let selecting: Bool
    var related = false
    var sort = PhotoSort.newest
    var beginSelection: (() -> Void)?
    let tap: (PhotoTile) -> Void

    var body: some View {
        Button { tap(tile) } label: {
            TileImage(
                photo: tile,
                model: model,
                framing: framing,
                selected: selected,
                selecting: selecting,
                zoomPlace: framing == .whole ? zoomPlace : nil
            )
            .accessibilityElement(children: .ignore)
        }.buttonStyle(.plain)
            .photoZoomSource(framing == .square ? zoomPlace : nil)
            .accessibilityLabel(tile.spokenTitle(orderedBy: sort))
            .accessibilityIdentifier(
                "\(related ? "related" : "photo")-\(tile.candidate?.assetID ?? tile.preview.key.assetID)"
            )
            .accessibilityAddTraits(selected ? .isSelected : [])
            .accessibilityActions {
                if beginSelection != nil {
                    Button("写真を選択") { select() }
                }
            }
            .contextMenu {
                if beginSelection != nil, !selecting {
                    PhotoTileMenu(model: model, tile: tile, select: select) { tap(tile) }
                }
            } preview: {
                TilePreview(model: model, tile: tile)
            }
    }

    private var zoomPlace: PhotoZoomPlace {
        PhotoZoomPlace(photo: tile.id, related: related)
    }

    private func select() {
        beginSelection?()
        model.select(tile, selected: true)
    }
}

private struct PhotoTileMenu: View {
    let model: LibraryModel
    let tile: PhotoTile
    let select: () -> Void
    let open: () -> Void

    var body: some View {
        Button("写真を選択", systemImage: "checkmark.circle", action: select)
        let favorite = tile.badges & 1 != 0
        let isReadOnly = model.isReadOnly(tile.preview.key)
        Button(favorite ? "お気に入りから削除" : "お気に入りに追加", systemImage: favorite ? "heart.slash" : "heart") {
            Task { await model.toggleFavorite(tile) }
        }.modifier(DisabledWhileBusy(model: model)).disabled(isReadOnly)
        Menu("共有", systemImage: "square.and.arrow.up") {
            share("現在の内容", .current)
            share("位置情報を除いた内容", .currentWithoutLocation)
            share("原本（位置情報などを含む）", .originals)
        }.modifier(DisabledWhileBusy(model: model)).disabled(isReadOnly)
        Button("写真を表示", systemImage: "arrow.up.left.and.arrow.down.right", action: open)
    }

    private func share(_ title: String, _ content: LibraryModel.SharedContent) -> some View {
        Button(title) {
            Task { await model.share(tile, content) }
        }
    }
}

private struct TilePreview: View {
    private static let bounds = CGSize(width: 340, height: 460)
    @ObservedObject var model: LibraryModel
    let tile: PhotoTile
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""

    /// Changes with the access to the photo, which must not stay in sight without it.
    private var identifier: String {
        model.tileID(tile.preview)
    }

    private var thumbnail: PlatformImage? {
        model.cachedImage(tile.preview.key, identifier as NSString, model.thumbnails)
    }

    var body: some View {
        if let thumbnail, thumbnail.size.width > 0, thumbnail.size.height > 0 {
            let scale = min(Self.bounds.width / thumbnail.size.width, Self.bounds.height / thumbnail.size.height)
            platformImage(imageIdentifier == identifier ? image ?? thumbnail : thumbnail).resizable()
                .frame(width: thumbnail.size.width * scale, height: thumbnail.size.height * scale)
                .task(id: identifier) {
                    let asked = identifier
                    let loaded = try? await model.preview(tile.preview)
                    if !Task.isCancelled {
                        imageIdentifier = asked
                        image = loaded
                    }
                }
        } else {
            TileImage(photo: tile, model: model, framing: .current, selected: false, selecting: false)
                .frame(width: 240)
        }
    }
}

struct TileImage: View {
    let photo: PhotoTile
    @ObservedObject var model: LibraryModel
    let framing: PhotoFraming
    let selected: Bool
    let selecting: Bool
    var zoomPlace: PhotoZoomPlace?

    var body: some View {
        TileContent(
            photo: photo,
            model: model,
            framing: framing,
            selected: selected,
            selecting: selecting,
            zoomPlace: zoomPlace,
            identifier: model.tileID(photo.preview, framing: framing),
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

struct UnavailablePhotoSymbol: View {
    var body: some View {
        Image(systemName: "photo").foregroundStyle(.secondary).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// Pass every presentation input by value so unrelated model publications
/// can leave geometry, raster and badge layout intact.
private struct TileContent: View {
    let photo: PhotoTile
    let model: LibraryModel
    let framing: PhotoFraming
    let selected: Bool
    let selecting: Bool
    let zoomPlace: PhotoZoomPlace?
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

    private var isCurrent: Bool {
        identifier == model.tileID(photo.preview, framing: framing)
    }

    /// A raster cached for the current access stays visible while it is validated again,
    /// and one with the other framing while its replacement is read.
    private var raster: PlatformImage? {
        guard isCurrent else { return nil }
        if imageIdentifier == identifier {
            return image
        }
        return cached(identifier) ?? cached(model.tileID(photo.preview, framing: framing.other))
    }

    private func cached(_ identifier: String) -> PlatformImage? {
        model.cachedImage(photo.preview.key, identifier as NSString, model.thumbnails)
    }

    /// A photo opens from its own edges, so the space beside a whole one stays out of the transition.
    private func picture(_ image: PlatformImage, in size: CGSize) -> some View {
        platformImage(image).resizable().aspectRatio(contentMode: framing.contentMode)
            .photoZoomSource(zoomPlace)
            .frame(width: size.width, height: size.height)
            .clipped()
            .background {
                if framing == .whole {
                    Rectangle().fill(.background)
                }
            }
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
                        picture(image, in: geometry.size)
                    }
                } else if let proof = pairProof, let sceneID {
                    OrdinaryLivePairRasterView(
                        session: model.ordinaryLivePairImages,
                        key: proof.parentKey,
                        sceneID: sceneID,
                        kind: .thumbnail
                    ) { image in
                        picture(image, in: geometry.size)
                            .accessibilityIdentifier("ordinaryLivePairThumbnail")
                    }
                } else if let raster {
                    picture(raster, in: geometry.size)
                    #if os(macOS)
                        .preference(key: GalleryRasterReady.self, value: true)
                    #endif
                    #if SUWOP_GALLERY_PERFORMANCE
                    .onAppear { GalleryTiles.appeared(String(photo.id)) }
                    #elseif SUWOP_VRT
                    .onAppear { thumbnailObservation?(.raster(String(photo.id), true)) }
                    .onDisappear { thumbnailObservation?(.raster(String(photo.id), false)) }
                    #endif
                    .id(identifier)
                } else if imageIdentifier == identifier {
                    UnavailablePhotoSymbol()
                }
                HStack(spacing: 4) {
                    if photo.badges & 1 != 0 {
                        Image(systemName: "heart.fill").tileBadge(framing)
                    }
                    if photo.playback == .live {
                        Image(systemName: "livephoto").tileBadge(framing)
                    } else if photo.playback == .video {
                        Image(systemName: "video.fill").tileBadge(framing)
                    }
                    if photo.badges & 8 != 0 {
                        Text(verbatim: photo.badges & 32 != 0 ? "RAW+JPEG" : "RAW")
                            .bold().lineLimit(1).minimumScaleFactor(0.6).tileBadge(framing).layoutPriority(1)
                    }
                    if readOnly {
                        Text("表示のみ").tileBadge(framing)
                    }
                    Spacer()
                    if photo.presence == .both {
                        Image(systemName: "checkmark.icloud.fill").tileBadge(framing)
                    }
                    if selecting {
                        Image(systemName: selected ? "checkmark.circle.fill" : "circle").font(.title3)
                            .foregroundStyle(selected ? Color.accentColor : .white)
                            .tileBadge(framing)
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
                guard !readOnly, isCurrent else { return }
                let loaded = try? await model.thumbnail(photo.preview, framing: framing)
                if !Task.isCancelled, isCurrent {
                    imageIdentifier = identifier
                    image = loaded
                }
            }
    }
}
