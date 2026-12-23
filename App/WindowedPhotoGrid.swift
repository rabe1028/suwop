#if SUWOP_GALLERY_PERFORMANCE
    import SuwopShell
    import SwiftUI

    struct PerformancePhotoGrid: View {
        let window: PhotoWindow
        let thumbnail: (PreviewRef) -> Image?
        let favorite: () -> Void
        let displayed: (Int64, Bool) -> Void
        @State private var current = 0
        @State private var visible: [Int] = []
        private let height: CGFloat = 92

        var body: some View {
            ScrollViewReader { reader in
                VStack {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(0 ..< window.rowCount, id: \.self) { row in
                                line(row).frame(height: height).id(row)
                            }
                        }.scrollTargetLayout()
                    }
                    .onScrollGeometryChange(for: Int.self) { geometry in
                        max(0, Int(geometry.visibleRect.minY / height))
                    } action: { _, row in
                        current = row
                        window.approach(row)
                    }
                    .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.01) { rows in
                        visible = rows
                        window.show(rows)
                    }
                    .onChange(of: window.visibleTile?.id, initial: true) { _, _ in observe() }
                    .onChange(of: lastVisible) { _, _ in observe() }
                    HStack {
                        Button("先頭") { reader.scrollTo(0, anchor: .top) }
                        Menu(window.band(at: current).map(heading) ?? "年") {
                            ForEach(window.bands) { band in
                                Button(heading(band)) { reader.scrollTo(band.id, anchor: .top) }
                            }
                        }
                        Slider(value: Binding(
                            get: { Double(min(current, max(1, window.rowCount - 1))) },
                            set: { reader.scrollTo(Int($0), anchor: .top) }
                        ), in: 0 ... Double(max(1, window.rowCount - 1)))
                        Button(action: favorite) { Image(systemName: "heart") }.accessibilityLabel("お気に入りを切り替える")
                    }.padding(.horizontal)
                    if let failure = window.failure {
                        Text(failure)
                    }
                }
            }
        }

        private var lastVisible: Bool {
            let row = window.rowCount - 1
            return visible.contains(row) && window.tile(row: row, column: 0) != nil
        }

        private func observe() {
            if let tile = window.visibleTile {
                displayed(tile.id, lastVisible)
            }
        }

        private func heading(_ band: PhotoWindow.Band) -> String {
            guard let instant = band.section.start.instant else { return "撮影日不明" }
            return Date(timeIntervalSince1970: instant).formatted(.dateTime.year())
        }

        @ViewBuilder private func line(_ row: Int) -> some View {
            if let band = window.band(at: row), band.id == row {
                Text(heading(band)).font(.title2.bold()).frame(maxWidth: .infinity, alignment: .leading).padding()
            } else {
                HStack(spacing: 2) {
                    ForEach(0 ..< PhotoWindow.columns, id: \.self) { column in
                        Rectangle().fill(.secondary.opacity(0.16)).overlay {
                            if let tile = window.tile(row: row, column: column) {
                                thumbnail(tile.preview)?.resizable().scaledToFill()
                                if tile.badges & 1 != 0 {
                                    Image(systemName: "heart.fill").foregroundStyle(.white)
                                }
                            }
                        }.clipped()
                    }
                }.padding(.vertical, 1)
            }
        }
    }
#endif
#if !SUWOP_GALLERY_PERFORMANCE || os(iOS)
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

    extension Grouping {
        var title: String {
            switch self {
            case .all: "すべて"
            case .days: "日"
            case .months: "月"
            case .years: "年"
            }
        }
    }

    struct PhotoGridMetrics {
        let columns: Int
        let edge: CGFloat

        init(width: CGFloat, density: Int) {
            columns = max(1, density, Int(width / (density == 5 ? 85 : 140)))
            edge = max(1, (width + 2) / CGFloat(columns) - 2)
        }
    }

    struct WindowedPhotoGrid: View {
        let model: LibraryModel
        let window: PhotoWindow
        var density = 3
        let selecting: Bool
        var selected: ((PhotoTile) -> Bool)?
        var beginSelection: (() -> Void)?
        let tap: (PhotoTile) -> Void
        @State private var current = 0
        @State private var position = ScrollPosition(edge: .top)
        #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
            @Environment(\.vrtThumbnailObservation) private var thumbnailObservation
        #endif

        var body: some View {
            GeometryReader { geometry in
                let metrics = PhotoGridMetrics(width: geometry.size.width, density: density)
                let count = metrics.columns
                let edge = metrics.edge
                ScrollViewReader { reader in
                    ScrollView {
                        if window.grouping == .all {
                            uniformRows(edge: edge, height: geometry.size.height)
                        } else {
                            LazyVStack(spacing: 2) {
                                ForEach(0 ..< window.rowCount, id: \.self) { row in
                                    line(row, edge: edge).id(row)
                                }
                            }.scrollTargetLayout()
                        }
                    }
                    .scrollPosition($position)
                    .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.01) { rows in
                        if window.grouping != .all {
                            window.show(rows)
                        }
                    }
                    .onScrollGeometryChange(for: Int.self) { max(0, Int($0.visibleRect.minY / (edge + 2)))
                    } action: { _, row in
                        current = row
                        window.approach(row)
                    }
                    .onChange(of: count, initial: true) { _, count in window.resize(count) }
                    .onChange(of: model.galleryNavigation.returnCursor?.id) { _, _ in
                        guard window === model.gallery,
                              let cursor = model.galleryNavigation.returnCursor else { return }
                        Task {
                            let row = await window.row(for: cursor)
                            guard window === model.gallery,
                                  model.galleryNavigation.returnCursor?.id == cursor.id else { return }
                            if let row {
                                if window.grouping == .all {
                                    let top = CGFloat(row - 1) * (edge + 2)
                                    position.scrollTo(y: max(0, top - (geometry.size.height - edge) / 2))
                                } else {
                                    reader.scrollTo(row, anchor: .center)
                                }
                            }
                            model.galleryNavigation.returnCursor = nil
                        }
                    }
                    #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                        thumbnailObservation?(.viewport($0))
                    }
                    #endif
                    .overlay(alignment: .trailing) {
                        if window.rowCount > 30 {
                            Slider(
                                value: Binding(
                                    get: { Double(min(current, window.rowCount - 1)) },
                                    set: { value in
                                        if window.grouping == .all {
                                            position.scrollTo(y: value.rounded(.down) * (edge + 2))
                                        } else {
                                            reader.scrollTo(Int(value), anchor: .top)
                                        }
                                    }
                                ),
                                in: 0 ... Double(max(
                                    1,
                                    window.rowCount - 1
                                ))
                            )
                            .frame(width: 160).rotationEffect(.degrees(90)).frame(width: 28)
                            .accessibilityLabel("写真の位置")
                        }
                    }
                    .overlay {
                        if let failure = window.failure {
                            Text(failure)
                        } else if window.layout?.total == 0 {
                            GalleryEmptyResults(model: model)
                        }
                    }
                }
            }
        }

        /// Row zero is an empty section header in the ungrouped grid. Represent
        /// the remaining offscreen rows with space, without a scroll target per row.
        private func uniformRows(edge: CGFloat, height: CGFloat) -> some View {
            let stride = edge + 2
            let total = max(0, window.rowCount - 1)
            let capacity = max(1, Int((height / stride).rounded(.up)))
            let first = min(current, max(0, total - capacity))
            let end = min(total, first + capacity + 1)
            let visible = (first + 1) ..< (end + 1)
            return VStack(spacing: 0) {
                Color.clear.frame(height: CGFloat(first) * stride)
                VStack(spacing: 2) {
                    ForEach(visible, id: \.self) { row in
                        line(row, edge: edge)
                    }
                }
                Color.clear.frame(height: CGFloat(total - end) * stride)
            }
            .onChange(of: visible, initial: true) { _, rows in
                window.show(Array(rows))
            }
        }

        @ViewBuilder private func line(_ row: Int, edge: CGFloat) -> some View {
            if let band = window.band(at: row), row == band.id {
                if window.grouping != .all {
                    HStack {
                        Text(heading(band)).font(.headline)
                        Spacer()
                        Text("\(band.section.count) 枚").font(.caption).foregroundStyle(.secondary)
                    }.padding(.horizontal, 12).padding(.vertical, 10).background(.regularMaterial)
                }
            } else {
                HStack(spacing: 2) {
                    ForEach(0 ..< window.width, id: \.self) { column in
                        if let tile = window.tile(row: row, column: column) {
                            let active = selected?(tile) ?? tile.selected
                            Button { tap(tile) } label: {
                                TileImage(photo: tile, model: model, selected: active, selecting: selecting)
                                    .accessibilityElement(children: .ignore)
                            }.buttonStyle(.plain).frame(width: edge, height: edge)
                            #if SUWOP_GALLERY_PERFORMANCE
                                .onAppear {
                                    if row == window.rowCount - 1 {
                                        GalleryTiles.reachedEnd = true
                                    }
                                }
                            #endif
                                .accessibilityLabel(tile.presence.title)
                                .accessibilityIdentifier("photo-\(tile.candidate?.assetID ?? tile.preview.key.assetID)")
                                .accessibilityAddTraits(active ? .isSelected : [])
                                .accessibilityActions {
                                    if let beginSelection {
                                        Button("写真を選択") { beginSelection()
                                            model.select(tile, selected: true)
                                        }
                                    }
                                }
                                .contextMenu {
                                    if let beginSelection {
                                        Button("写真を選択", systemImage: "checkmark.circle") {
                                            beginSelection()
                                            model.select(tile, selected: true)
                                        }
                                        let favorite = tile.badges & 1 != 0
                                        Button(
                                            favorite ? "お気に入りから削除" : "お気に入りに追加",
                                            systemImage: favorite ? "heart.slash" : "heart"
                                        ) {
                                            Task { await model.toggleFavorite(tile) }
                                        }.modifier(DisabledWhileBusy(model: model))
                                        if !selecting {
                                            Button(
                                                "写真を表示",
                                                systemImage: "arrow.up.left.and.arrow.down.right"
                                            ) { tap(tile) }
                                        }
                                    }
                                }
                        } else {
                            Color.clear.frame(width: edge, height: edge)
                        }
                    }
                }.frame(height: edge)
            }
        }

        private func heading(_ band: PhotoWindow.Band) -> String {
            guard let instant = band.section.start.instant else { return "撮影日不明" }
            let date = Date(timeIntervalSince1970: instant)
            switch window.grouping {
            case .years: return date.formatted(.dateTime.year())
            case .months: return date.formatted(.dateTime.year().month())
            default: return date.formatted(date: .long, time: .omitted)
            }
        }
    }

    private struct GalleryEmptyResults: View {
        @ObservedObject var model: LibraryModel

        var body: some View {
            if !model.isBusy {
                ContentUnavailableView("写真が見つかりません", systemImage: "magnifyingglass")
            }
        }
    }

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
                    Rectangle().fill(.secondary.opacity(0.15))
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
#endif
