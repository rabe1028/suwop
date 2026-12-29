import Photos
import SuwopShell
import SwiftUI

/// A shell snapshot (e.g. the start of a single native write) is not a
/// reason to rebuild the navigation stacks, menus and sheets. Keep the
/// common unselected library stable. The window, status and busy actions
/// subscribe directly to the data they display.
struct GalleryTabs<Content: View>: View, Equatable {
    struct State: Equatable {
        let sceneID: String
        let model: ObjectIdentifier
        let window: ObjectIdentifier?
        let destinations: [GalleryStorageChoice]
        let loadingEmpty: Bool
        let tab: Int
        let empty: Bool
        let noMatches: Bool
        let showOrganization: Bool
        let selecting: Bool
        let browse: LibraryBrowse
    }

    let state: State
    @ViewBuilder let content: () -> Content

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.state == rhs.state
    }

    var body: some View {
        content()
    }
}

struct DisabledWhileBusy: ViewModifier {
    @ObservedObject var model: LibraryModel

    func body(content: Content) -> some View {
        content.disabled(model.isBusy)
    }
}

/// Evaluates its content when one value changes rather than for every published snapshot.
/// `equatable()` would not do: SwiftUI prepares that comparison in the background
/// and builds everything again until it is ready, which is while the library opens.
struct LibraryFollower<Value: Equatable, Content: View>: View {
    let model: LibraryModel
    let value: (LibraryModel) -> Value
    @ViewBuilder let content: (Value) -> Content
    @State private var followed: Value?

    var body: some View {
        content(followed ?? value(model))
            .modifier(LibraryFollowing(model: model, value: value, followed: $followed))
    }
}

private struct LibraryFollowing<Value: Equatable>: ViewModifier {
    @ObservedObject var model: LibraryModel
    let value: (LibraryModel) -> Value
    @Binding var followed: Value?

    func body(content: Content) -> some View {
        content.onChange(of: value(model)) { _, next in followed = next }
    }
}

struct GalleryFooter<Content: View>: View {
    @ObservedObject var model: LibraryModel
    @ViewBuilder let content: () -> Content
    @State private var showingProgress = false

    var body: some View {
        VStack(spacing: 4) {
            content()
            if showingProgress, model.isBusy {
                HStack { ProgressView().controlSize(.small)
                    LibraryProgressText(progress: model.progress, fallback: model.view?.status ?? "")
                        .font(.caption).lineLimit(2)
                    Button("停止") { model.stop() }
                }
            }
        }.padding(10)
            // Keep the grid height stable for fast writes. Busy actions
            // are disabled immediately; only the visual feedback waits.
            .task(id: model.isBusy) {
                showingProgress = false
                guard model.isBusy else { return }
                do {
                    try await Task.sleep(for: .milliseconds(150))
                } catch { return }
                if !Task.isCancelled, model.isBusy {
                    showingProgress = true
                }
            }
    }
}

#if os(macOS)
    struct GalleryRasterReady: PreferenceKey {
        static let defaultValue = false

        static func reduce(value: inout Bool, nextValue: () -> Bool) {
            value = value || nextValue()
        }
    }

    /// Render the first viewport from the live, authorized window before
    /// AppKit builds the tabs and menus. Never hold an image or page snapshot
    /// across an access change. Keep the grid mounted after the handoff.
    struct OpeningGallery: View {
        @ObservedObject var model: LibraryModel
        let sceneID: String
        @AppStorage("galleryDensity") private var density = 3
        @State private var showProgress = false
        @State private var hasRaster = false
        @State private var mounting = false
        @State private var ready = false

        init(model: LibraryModel, sceneID: String = UUID().uuidString) {
            self.model = model
            self.sceneID = sceneID
            // A second window must not redirect the first window's viewport.
            _ready = State(initialValue: model.gallery != nil)
        }

        private var bypass: Bool {
            if model.errorMessage != nil || model.runtimeRecovery != .idle || model.view?.appleScanActive == true {
                return true
            }
            let awaitingGrant = model.appleAuthorization == .authorized && model.libraryInfo?.appleAccess != .full
            if let gallery = model.gallery, gallery.grouping != .all || gallery.failure != nil {
                return true
            }
            return !awaitingGrant && model.settled && !model.isBusy && model.browser?.total == 0
        }

        var body: some View {
            ZStack {
                if mounting || ready {
                    InteractiveGallery(model: model, sceneID: sceneID)
                        .onPreferenceChange(GalleryRasterReady.self) { rendered in
                            if rendered {
                                ready = true
                            }
                        }
                }
                if !ready {
                    if let window = model.gallery, window.grouping == .all {
                        firstRows(window)
                            .id(ObjectIdentifier(window))
                            .clipped().padding(.top, 38).padding(.bottom, 36)
                            .background(.background)
                            .accessibilityHidden(true)
                            .onPreferenceChange(GalleryRasterReady.self) { rendered in
                                if rendered {
                                    hasRaster = true
                                }
                            }
                    }
                    if showProgress, model.gallery?.visibleTile == nil {
                        ProgressView()
                    }
                }
            }
            .task(id: hasRaster) {
                guard hasRaster, !ready else { return }
                // Let the opening images draw before building the tabs and
                // menus. A single yield can still run in the same frame.
                do {
                    try await Task.sleep(for: .milliseconds(17))
                } catch { return }
                if !Task.isCancelled, !ready {
                    mounting = true
                }
            }
            .onChange(of: ready || bypass, initial: true) { _, skip in
                if skip {
                    ready = true
                }
            }
            .task {
                // A failed thumbnail or slow provider cannot strand the user
                // without Stop or settings.
                guard !ready else { return }
                let deadline = ContinuousClock.now + .seconds(1)
                do {
                    try await Task.sleep(for: .milliseconds(150))
                    guard !ready else { return }
                    showProgress = true
                    try await Task.sleep(until: deadline, clock: .continuous)
                } catch { return }
                if !Task.isCancelled {
                    ready = true
                }
            }
        }

        private func firstRows(_ window: PhotoWindow) -> some View {
            GeometryReader { geometry in
                let metrics = PhotoGridMetrics(width: geometry.size.width, density: density)
                let columns = metrics.columns
                let edge = metrics.edge
                let total = Int(window.layout?.total ?? 0)
                let rows = min(1 + Int(geometry.size.height / (edge + 2)), (total + columns - 1) / columns)
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(0 ..< rows, id: \.self) { row in
                        HStack(spacing: 2) {
                            ForEach(0 ..< columns, id: \.self) { column in
                                let offset = row * columns + column
                                if let tile = window.tile(
                                    row: offset / window.width + 1,
                                    column: offset % window.width
                                ) {
                                    TileImage(photo: tile, model: model, selected: tile.selected, selecting: false)
                                        .frame(width: edge, height: edge)
                                }
                            }
                        }
                    }
                }
                .onAppear {
                    // The regular grid owns the viewport as soon as it mounts.
                    // Never resize a shared window for the opening surface.
                    if !mounting, window.visibleTile == nil {
                        window.show([1])
                    }
                }
            }
        }
    }
#endif

/// Keep a tab's stack and scroll position once visited, but do not mount a
/// second grid or the album list while opening the library.
struct GalleryTab<Content: View>: View {
    let selected: Bool
    @ViewBuilder let content: () -> Content
    @State private var visited = false

    var body: some View {
        if selected || visited {
            content().onAppear { visited = true }
        } else {
            Color.clear
        }
    }
}

extension OriginalMatchFilter {
    var title: String {
        switch self {
        case .matchingCopies: "複数の保存先で一致"
        case .noMatch: "照合済み・一致なし"
        case .needsReview: "照合未完了"
        }
    }
}
