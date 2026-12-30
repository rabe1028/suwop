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

/// Photos continue under the translucent bars, so rows are counted from the top of the screen.
struct WindowedPhotoGrid<Header: View>: View {
    private struct Viewport: Equatable {
        let window: PhotoWindow
        let rows: Range<Int>
    }

    private struct Reached {
        let window: PhotoWindow
        let row: Int
    }

    let model: LibraryModel
    let window: PhotoWindow
    let selecting: Bool
    var selected: ((PhotoTile) -> Bool)?
    var select: (([PhotoTile], Bool) -> Void)?
    var beginSelection: (() -> Void)?
    var navigation: GalleryNavigation?
    var showsEmptyMessage = true
    let tap: (PhotoTile) -> Void
    /// Gets a way to bring one of its own rows of photos into sight, counted from the top of the header.
    @ViewBuilder let header: (PhotoGridMetrics, _ show: @escaping (CGFloat) -> Void) -> Header
    @AppStorage("galleryDensity") private var density = 3
    @AppStorage(PhotoFraming.setting) private var framing = PhotoFraming.square
    @State private var reached: Reached?
    @State private var headerHeight: CGFloat = 0
    @State private var position = ScrollPosition(edge: .top)
    @State private var moving = false
    @State private var pinched: CGFloat = 1
    @State private var place = PhotoGridPlace()
    #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
        @Environment(\.vrtThumbnailObservation) private var thumbnailObservation
    #endif

    /// Other photos start from the top at once: SwiftUI drops a second change of the same rows in one frame.
    private var current: Int {
        reached.flatMap { $0.window == window ? $0.row : nil } ?? 0
    }

    var body: some View {
        GeometryReader { geometry in
            if geometry.size.width > 0, geometry.size.height > 0 {
                grid(PhotoGridScreen(geometry, density: density))
            }
        }
    }

    private func grid(_ screen: PhotoGridScreen) -> some View {
        photos(screen)
            .onChange(of: screen.metrics, initial: true) { previous, next in reflow(from: previous, to: next) }
            .task(id: PhotoArrival(navigation, window: window)) { await arrive(screen) }
            .onPhotoSweep(enabled: selecting, pinch: pinch) { place.edge + $0.y >= headerHeight } moved: {
                sweep(at: $0, screen: screen)
            }
            .overlay(alignment: .trailing) {
                if isLong {
                    scrubber(screen)
                }
            }
            .overlay { message }
    }

    private func photos(_ screen: PhotoGridScreen) -> some View {
        ScrollView {
            VStack(spacing: 0) {
                header(screen.metrics) { show($0, in: screen) }
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { headerHeight = $0 }
                rows(screen)
            }
        }
        .scrollPosition($position)
        .scrollIndicators(isLong ? .hidden : .automatic)
        .coordinateSpace(.named(PhotoGridPlace.space))
        .onScrollPhaseChange { _, phase in moving = phase.isScrolling }
        .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.01) { rows in
            if window.grouping != .all, let first = rows.min() {
                reached = Reached(window: window, row: first)
                window.show(rows)
            }
        }
        .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.y + $0.contentInsets.top } action: { _, edge in
            place.edge = edge
        }
        .onScrollGeometryChange(for: Int.self) { scroll in
            max(0, Int((scroll.contentOffset.y - headerHeight) / screen.metrics.stride))
        } action: { _, row in
            if window.grouping == .all {
                reached = Reached(window: window, row: row)
                window.approach(row)
            }
        }
        .onAppear { pass(screen) }
        .onChange(of: current) { _, _ in pass(screen) }
        .onChange(of: window.visibleTile?.id) { _, _ in pass(screen) }
        .onChange(of: window) { _, _ in start(screen) }
        .onChange(of: selecting) { _, _ in place.stopChoosing() }
        .onDisappear { place.stopChoosing() }
        #if SUWOP_VRT && !SUWOP_GALLERY_PERFORMANCE
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: {
                thumbnailObservation?(.viewport($0))
            }
        #endif
    }

    @ViewBuilder private var message: some View {
        if let failure = window.failure {
            Text(failure)
        } else if window.layout == nil {
            ProgressView()
        } else if showsEmptyMessage, window.layout?.total == 0 {
            GalleryEmptyResults(model: model, window: window)
        }
    }

    @ViewBuilder private func rows(_ screen: PhotoGridScreen) -> some View {
        if window.grouping == .all {
            uniformRows(screen)
        } else {
            LazyVStack(spacing: PhotoGridMetrics.spacing) {
                ForEach(0 ..< window.rowCount, id: \.self) { row in
                    line(row, edge: screen.metrics.edge).id(row).background {
                        if selecting {
                            RowPlace(row: row, place: place)
                        }
                    }
                }
            }.scrollTargetLayout()
        }
    }

    /// Row zero is an empty section header in the ungrouped grid. Represent
    /// the remaining offscreen rows with space, without a scroll target per row.
    private func uniformRows(_ screen: PhotoGridScreen) -> some View {
        let metrics = screen.metrics
        let total = max(0, window.rowCount - 1)
        let capacity = metrics.rows(filling: screen.full)
        let first = min(current, max(0, total - capacity))
        let end = min(total, first + capacity + 1)
        let visible = (first + 1) ..< (end + 1)
        return VStack(spacing: 0) {
            Color.clear.frame(height: CGFloat(first) * metrics.stride)
            VStack(spacing: PhotoGridMetrics.spacing) {
                ForEach(visible, id: \.self) { row in
                    line(row, edge: metrics.edge)
                }
            }
            Color.clear.frame(height: CGFloat(total - end) * metrics.stride)
        }
        .onChange(of: Viewport(window: window, rows: visible), initial: true) { _, viewport in
            window.show(Array(viewport.rows))
        }
    }

    @ViewBuilder private func line(_ row: Int, edge: CGFloat) -> some View {
        if let band = window.band(at: row), row == band.id {
            if window.grouping != .all {
                PhotoDayHeader(section: band.section, sort: window.spec.sort, selecting: selecting) { selectDay(band) }
            }
        } else {
            HStack(spacing: PhotoGridMetrics.spacing) {
                ForEach(0 ..< window.width, id: \.self) { column in
                    if let tile = window.drawnTile(row: row, column: column) {
                        PhotoTileButton(
                            model: model,
                            tile: tile,
                            framing: framing,
                            selected: isSelected(tile),
                            selecting: selecting,
                            sort: window.spec.sort,
                            beginSelection: beginSelection,
                            tap: tap
                        ).frame(width: edge, height: edge)
                        #if SUWOP_GALLERY_PERFORMANCE
                            .onAppear {
                                if row == window.rowCount - 1 {
                                    GalleryTiles.reachedEnd = true
                                }
                            }
                        #endif
                    } else {
                        PhotoPlaceholder().opacity(window.hasPhoto(row: row, column: column) ? 1 : 0)
                            .frame(width: edge, height: edge)
                    }
                }
            }.frame(height: edge)
        }
    }
}

private extension WindowedPhotoGrid {
    var isLong: Bool {
        window.rowCount > 30
    }

    func isSelected(_ tile: PhotoTile) -> Bool {
        selected?(tile) ?? tile.selected
    }

    func choose(_ tiles: [PhotoTile], _ selected: Bool) {
        if let select {
            select(tiles, selected)
        } else {
            model.select(tiles, selected: selected)
        }
    }

    func selectDay(_ band: PhotoWindow.Band) {
        let cleared = model.choice.cleared
        place.choosing?.cancel()
        place.choosing = Task {
            guard let tiles = try? await window.tiles(in: band), !Task.isCancelled,
                  cleared == model.choice.cleared else { return }
            choose(tiles, !tiles.allSatisfy(isSelected))
        }
    }

    /// Other photos can take over the same scroll view. A new one makes the system build the bars again.
    func start(_ screen: PhotoGridScreen) {
        window.resize(screen.metrics.columns)
        place.jump?.cancel()
        place.stopChoosing()
        place.edge = 0
        position.scrollTo(edge: .top)
        navigation?.passed(nil, showsDay: true)
    }

    func scroll(toEdge y: CGFloat) {
        position.scrollTo(y: max(0, y))
    }

    func show(_ top: CGFloat, in screen: PhotoGridScreen) {
        let above = top - place.edge
        if above < 0 || above + screen.metrics.edge > screen.height {
            scroll(toEdge: top - (screen.height - screen.metrics.edge) / 2)
        }
    }

    func top(of row: Int, metrics: PhotoGridMetrics) -> CGFloat {
        headerHeight + CGFloat(row - 1) * metrics.stride
    }

    func scrubber(_ screen: PhotoGridScreen) -> some View {
        TimelineScrubber(
            window: window,
            row: current,
            lastRow: max(1, window.rowCount - screen.metrics.rows(filling: screen.height)),
            moving: moving
        ) { target in
            switch target {
            case let .row(row) where window.grouping == .all:
                scroll(toEdge: row == 0 ? 0 : top(of: row + 1, metrics: screen.metrics))
            case let .row(row): position.scrollTo(id: row, anchor: .top)
            case let .month(start):
                place.jump?.cancel()
                place.jump = Task {
                    if let row = await window.row(for: start), !Task.isCancelled, let band = window.band(at: row) {
                        position.scrollTo(id: band.id, anchor: .top)
                    }
                }
            }
        }
        .padding(.vertical, 8)
    }

    func pass(_ screen: PhotoGridScreen) {
        guard let navigation else { return }
        let hidden = place.edge - headerHeight
        let row = window.grouping == .all ? 1 + max(0, Int(hidden / screen.metrics.stride)) : current + 1
        if hidden < screen.metrics.edge {
            navigation.passed(nil, showsDay: true)
        } else if let tile = window.tile(row: row, column: 0) ?? window.visibleTile {
            navigation.passed(tile.cursor, showsDay: true)
        }
    }

    func reflow(from previous: PhotoGridMetrics, to next: PhotoGridMetrics) {
        window.resize(next.columns)
        let point = place.pinch ?? .zero
        place.pinch = nil
        guard previous != next, place.edge > headerHeight || point != .zero else { return }
        if window.grouping == .all {
            let y = place.edge + point.y - headerHeight
            let index = max(0, Int(y / previous.stride)) * previous.columns + previous.column(at: point.x)
            let row = 1 + index / next.columns
            scroll(toEdge: top(of: row, metrics: next) - point.y)
        } else if let first = navigation?.first ?? window.visibleTile?.cursor {
            Task {
                if let row = await window.row(for: first) {
                    position.scrollTo(id: row, anchor: .top)
                }
            }
        }
    }

    var pinch: some Gesture {
        MagnifyGesture(minimumScaleDelta: 0.05).onChanged { value in
            guard let next = PhotoGridMetrics.density(from: density, magnified: value.magnification / pinched)
            else { return }
            pinched = value.magnification
            place.pinch = value.startLocation
            density = next
        }.onEnded { _ in pinched = 1 }
    }

    func arrive(_ screen: PhotoGridScreen) async {
        guard let navigation, let destination = navigation.destination(for: window),
              window.layout != nil else { return }
        let row = await window.row(for: destination.cursor)
        guard !Task.isCancelled, navigation.destination == destination, row != nil || !window.isOutdated
        else { return }
        if let row, window.grouping == .all {
            let top = top(of: row, metrics: screen.metrics)
            if destination.atTop {
                scroll(toEdge: top)
            } else {
                show(top, in: screen)
            }
        } else if let row {
            let target = destination.atTop ? window.band(at: row)?.id ?? row : row
            position.scrollTo(id: target, anchor: destination.atTop ? .top : .center)
        }
        navigation.arrived()
    }

    func sweep(at location: CGPoint?, screen: PhotoGridScreen) {
        guard let location else { return place.endSweep() }
        cover(location, screen: screen)
        place.follow(location, height: screen.height) { finger, speed in
            scroll(toEdge: place.edge + speed)
            cover(finger, screen: screen)
        }
    }

    func cover(_ location: CGPoint, screen: PhotoGridScreen) {
        let metrics = screen.metrics
        let row: Int? = if window.grouping == .all {
            metrics.row(at: place.edge + location.y - headerHeight)
        } else {
            place.row(at: location.y)
        }
        place.sweep(
            to: row.map { $0 * metrics.columns + metrics.column(at: location.x) },
            tile: { window.tile(row: $0 / metrics.columns, column: $0 % metrics.columns) },
            isSelected: isSelected,
            select: choose
        )
    }
}

extension WindowedPhotoGrid where Header == EmptyView {
    init(
        model: LibraryModel,
        window: PhotoWindow,
        selecting: Bool,
        selected: ((PhotoTile) -> Bool)? = nil,
        select: (([PhotoTile], Bool) -> Void)? = nil,
        beginSelection: (() -> Void)? = nil,
        navigation: GalleryNavigation? = nil,
        tap: @escaping (PhotoTile) -> Void
    ) {
        self.init(
            model: model,
            window: window,
            selecting: selecting,
            selected: selected,
            select: select,
            beginSelection: beginSelection,
            navigation: navigation,
            tap: tap,
            header: { _, _ in EmptyView() }
        )
    }
}

/// Reads where a row is while a drag can select photos.
private struct RowPlace: View {
    let row: Int
    let place: PhotoGridPlace

    var body: some View {
        Color.clear
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(PhotoGridPlace.space)) } action: {
                place.rows[row] = $0
            }
            .onDisappear { place.rows[row] = nil }
    }
}

private struct PhotoDayHeader: View {
    let section: DateSection
    let sort: PhotoSort
    let selecting: Bool
    let selectDay: () -> Void

    var body: some View {
        HStack {
            Text(title).font(.headline).accessibilityAddTraits(.isHeader)
            Spacer()
            if selecting {
                Button("この日を選択", action: selectDay).font(.subheadline)
            } else {
                Text("\(section.count.formatted()) 枚").font(.subheadline).foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 16).padding(.top, 18).padding(.bottom, 8)
    }

    private var title: String {
        guard let instant = section.start.instant else { return sort.unknownDate }
        return Date(timeIntervalSince1970: instant).formatted(.dateTime.year().month().day().weekday())
    }
}

struct GalleryEmptyResults: View {
    @ObservedObject var model: LibraryModel
    let window: PhotoWindow

    var body: some View {
        if !model.isBusy {
            ContentUnavailableView {
                Label("写真が見つかりません", systemImage: "magnifyingglass")
            } actions: {
                if window == model.gallery, model.libraryBrowse.isFiltered {
                    Button("絞り込みを解除") { model.show(model.libraryBrowse.unfiltered) }
                } else if window == model.gallery, model.libraryBrowse.hidesScreenshots {
                    Button("スクリーンショットを表示") {
                        var next = model.libraryBrowse
                        next.hidesScreenshots = false
                        model.show(next)
                    }
                }
            }
        }
    }
}
