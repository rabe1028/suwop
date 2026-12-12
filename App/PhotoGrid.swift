import SuwopShell
import SwiftUI

#if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
    enum VRTThumbnailEvent {
        case viewport(CGRect)
        case tileFrame(String, CGRect)
        case tileRemoved(String)
        case raster(String, Bool)
    }

    private struct VRTThumbnailObservationKey: EnvironmentKey {
        static let defaultValue: (@MainActor @Sendable (VRTThumbnailEvent) -> Void)? = nil
    }

    extension EnvironmentValues {
        var vrtThumbnailObservation: (@MainActor @Sendable (VRTThumbnailEvent) -> Void)? {
            get { self[VRTThumbnailObservationKey.self] }
            set { self[VRTThumbnailObservationKey.self] = newValue }
        }
    }
#endif

struct PhotoGrid: View {
    @ObservedObject var model: LibraryModel
    let density: Int
    let timeline: TimelineGrouping
    let sort: PhotoSort
    @Binding var selecting: Bool
    let open: (AssetKey) -> Void
    #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
        @Environment(\.vrtThumbnailObservation) private var thumbnailObservation
    #endif

    var body: some View {
        GeometryReader { geometry in
            let count = max(density, Int(geometry.size.width / (density == 5 ? 85 : 140)))
            ScrollView {
                LazyVGrid(
                    columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: count),
                    spacing: 2,
                    pinnedViews: .sectionHeaders
                ) {
                    ForEach(model.timelineSections(grouping: timeline, sort: sort)) { section in
                        Section {
                            ForEach(section.photos) { row in
                                tile(row.photo)
                            }
                        } header: {
                            if let heading = section.heading {
                                HStack { Text(heading).font(.headline)
                                    Spacer()
                                    Text("\(section.photos.count) 枚").font(.caption).foregroundStyle(.secondary)
                                }
                                .padding(.horizontal, 12).padding(.vertical, 10).background(.regularMaterial)
                            }
                        }
                    }
                }
            }
            #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
                thumbnailObservation?(.viewport(frame))
            }
            #endif
            .overlay {
                if model.visiblePhotos.isEmpty, !model.isBusy {
                    ContentUnavailableView(
                        "写真が見つかりません",
                        systemImage: "magnifyingglass",
                        description: Text("検索条件やフィルターを変更してください。")
                    )
                }
            }
        }
        .onDisappear { model.gridDisappeared() }
    }

    private func tile(_ photo: UnifiedPhoto) -> some View {
        Button {
            if selecting {
                model.toggleGalleryPhoto(photo.id)
            } else if let key = photo.assets.first?.key {
                open(key)
            }
        } label: {
            PhotoTile(
                photo: photo,
                model: model,
                selected: model.isGallerySelected(photo),
                selecting: selecting
            )
            .accessibilityElement(children: .ignore)
        }.buttonStyle(.plain)
            .onAppear { model.thumbnailAppeared(photo) }
            .accessibilityLabel(
                "\(photo.name)、\(photo.presence.title)\(photo.rawFormatTitle.map { "、" + $0 } ?? "")\(photo.isFavorite ? "、お気に入り" : "")"
            )
            .accessibilityIdentifier("photo-\(photo.assets.first?.key.assetID ?? photo.id)")
            .accessibilityAddTraits(model.isGallerySelected(photo) ? .isSelected : [])
            .disabled(selecting && model.operationKeys(photo).isEmpty)
            .accessibilityActions {
                if !model.operationKeys(photo).isEmpty {
                    Button("写真を選択") {
                        selecting = true
                        model.selectGalleryPhotos([photo.id], selected: true)
                    }
                }
            }
            .contextMenu {
                Button("写真を選択", systemImage: "checkmark.circle") {
                    selecting = true
                    model.selectGalleryPhotos([photo.id], selected: true)
                }.disabled(model.operationKeys(photo).isEmpty)
                Button(
                    photo.isFavorite ? "お気に入りから削除" : "お気に入りに追加",
                    systemImage: photo.isFavorite ? "heart.slash" : "heart"
                ) {
                    model.favorite([photo], value: !photo.isFavorite)
                }.disabled(model.isBusy || model.operationKeys(photo).isEmpty)
                Button("写真を表示", systemImage: "arrow.up.left.and.arrow.down.right") {
                    if let key = photo.assets.first?.key {
                        open(key)
                    }
                }
            }
    }
}

struct PhotoTile: View {
    let photo: UnifiedPhoto
    @ObservedObject var model: LibraryModel
    let selected: Bool
    let selecting: Bool
    @Environment(\.protectionSceneID) private var sceneID
    #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
        @Environment(\.vrtThumbnailObservation) private var thumbnailObservation
    #endif
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""
    var body: some View {
        GeometryReader { geometry in
            ZStack(alignment: .bottomLeading) {
                Rectangle().fill(.secondary.opacity(0.15))
                if let proof = model.selectedPresentation(photo), let sceneID {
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
                } else if let proof = model.pairedPresentation(photo), let sceneID {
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
                } else if let image, imageIdentifier == model.previewIdentifier(photo) {
                    platformImage(image).resizable().scaledToFill().frame(
                        width: geometry.size.width,
                        height: geometry.size.height
                    ).clipped()
                    #if SUWOP_GALLERY_PERFORMANCE
                        .onAppear { GalleryTiles.appeared(photo.id) }
                    #elseif SUWOP_VRT
                        .onAppear { thumbnailObservation?(.raster(photo.id, true)) }
                        .onDisappear { thumbnailObservation?(.raster(photo.id, false)) }
                    #endif
                } else {
                    Image(systemName: "photo").frame(maxWidth: .infinity, maxHeight: .infinity)
                        .foregroundStyle(.secondary)
                }
                HStack(spacing: 4) {
                    if photo.isFavorite {
                        Image(systemName: "heart.fill")
                    }
                    if photo.resources.contains(where: { $0.role == .liveVideo }) {
                        Image(systemName: "livephoto")
                    } else if photo.resources.contains(where: { $0.role == .video }) {
                        Image(systemName: "video.fill")
                    }
                    if let format = photo.rawFormatTitle {
                        Text(format).bold()
                    }
                    if model.isReadOnlyPresentation(photo) {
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
                thumbnailObservation?(.tileFrame(photo.id, frame))
            }
            .onDisappear { thumbnailObservation?(.tileRemoved(photo.id)) }
        #endif
            .task(id: model.previewIdentifier(photo)) {
                image = nil
                guard !model.isReadOnlyPresentation(photo) else { return }
                let identifier = model.previewIdentifier(photo)
                let loaded = try? await model.thumbnail(photo)
                if !Task.isCancelled, identifier == model.previewIdentifier(photo) {
                    imageIdentifier = identifier
                    image = loaded
                }
            }
    }
}
