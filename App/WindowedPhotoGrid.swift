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

struct WindowedPhotoGrid: View {
    let model: LibraryModel
    let window: PhotoWindow
    var density = 3
    let selecting: Bool
    var selected: ((PhotoTile) -> Bool)?
    var beginSelection: (() -> Void)?
    var navigation: GalleryNavigation?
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
                .task(id: PhotoArrival(navigation, window: window)) {
                    guard let navigation, let destination = navigation.destination(for: window),
                          window.layout != nil else { return }
                    let row = await window.row(for: destination.cursor)
                    guard !Task.isCancelled, navigation.destination == destination, row != nil || !window.isOutdated
                    else { return }
                    if let row {
                        if window.grouping == .all {
                            let top = CGFloat(row - 1) * (edge + 2)
                            position.scrollTo(y: max(0, top - (geometry.size.height - edge) / 2))
                        } else {
                            reader.scrollTo(row, anchor: .center)
                        }
                    }
                    navigation.arrived()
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
                            .photoZoomSource(PhotoZoomPlace(photo: tile.id, related: false))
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
