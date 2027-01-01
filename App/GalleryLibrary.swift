import SuwopShell
import SwiftUI

/// Owns the bars. The system builds a toolbar and its menus from scratch each time this is evaluated,
/// so the photos, counts and progress follow the model in views of their own.
struct GalleryLibrary: View {
    struct Inputs: Equatable {
        let isEmpty: Bool
        let destinations: [GalleryStorageChoice]

        @MainActor init(_ model: LibraryModel) {
            isEmpty = model.browser?.total == 0 && !model.isBusy
            destinations = model.galleryStorageChoices
        }
    }

    let model: LibraryModel
    let navigation: GalleryNavigation
    let inputs: Inputs
    @Binding var browse: LibraryBrowse
    @Binding var selecting: Bool
    @Binding var sheet: GallerySheet?
    let open: (ViewerRequest) -> Void
    @State private var confirmsIndexing = false
    @State private var choosesConditions = false
    @State private var kinds = KindCounts()
    @Environment(\.verticalSizeClass) private var height

    private var hasTimelineAbove: Bool {
        height == .compact
    }

    var body: some View {
        NavigationStack {
            Group {
                if inputs.isEmpty {
                    EmptyLibrary(model: model)
                } else {
                    LibraryFollower(model: model, value: \.gallery) { shared in
                        SceneGallery(model: model, shared: shared) { window in
                            LibraryPhotos(
                                model: model,
                                window: window,
                                navigation: navigation,
                                browse: $browse,
                                selecting: $selecting,
                                open: open
                            )
                        }
                    }
                }
            }
            .navigationTitle(browse.title ?? "ライブラリ")
            .modifier(LibrarySubtitle(model: model, navigation: navigation))
            .leadingTitle()
            .toolbar { toolbar }
            .safeAreaBar(edge: .bottom) {
                VStack(spacing: 8) {
                    LibraryActivity(model: model)
                    if selecting {
                        GallerySelectionBar(model: model, spec: { model.view?.browser }, open: open)
                    } else if !inputs.isEmpty {
                        LibraryConditionBar(destinations: inputs.destinations, browse: $browse)
                        if !hasTimelineAbove {
                            timeline.padding(.horizontal).padding(.bottom, 8)
                        }
                    }
                }
            }
            .tabBarHidden(selecting)
        }
        .modifier(KindCounting(model: model, counts: kinds, spec: browse.options))
        .sheet(isPresented: $choosesConditions) { LibraryConditionsView(model: model, browse: $browse) }
        .confirmationDialog("原本をダウンロードして照合しますか？", isPresented: $confirmsIndexing, titleVisibility: .visible) {
            Button("原本を照合") { model.indexOriginals() }
        } message: {
            Text("""
            未照合の原本は \(model.pendingAppleCount.formatted()) 件です。\
            iCloud・Amazon Photos 上の原本を取得する場合があります。元の写真は変更しません。
            """)
        }
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if hasTimelineAbove, !selecting, !inputs.isEmpty {
            ToolbarItem(placement: .navigation) { timeline.frame(width: 260) }
                .sharedBackgroundVisibility(.hidden)
        }
        if !inputs.isEmpty || selecting {
            if browse.grouping.showsPhotos {
                GallerySelectionToolbar(model: model, window: { model.gallery }, selecting: $selecting)
            }
            ToolbarItem(placement: .primaryAction) {
                LibraryFilterMenu(
                    model: model,
                    destinations: inputs.destinations,
                    kinds: kinds,
                    browse: $browse,
                    choosesConditions: $choosesConditions
                )
            }
        }
        ToolbarItem(placement: .primaryAction) {
            LibraryOptionsMenu(
                model: model,
                isAlone: inputs.isEmpty && !selecting,
                sort: $browse.sort,
                sheet: $sheet,
                confirmsIndexing: $confirmsIndexing,
                startSlideshow: startSlideshow
            )
        }
    }

    private func startSlideshow() {
        Task {
            if let spec = model.view?.browser, let request = await model.slideshow(ofSelected: spec) {
                open(request)
            }
        }
    }

    private var timeline: some View {
        Picker("日付別表示", selection: $browse.grouping) {
            ForEach(Grouping.timeline, id: \.self) { Text($0.title).tag($0) }
        }
        .pickerStyle(.segmented).labelsHidden().frame(maxWidth: 360)
        .disabled(browse.sort == .name)
        #if os(macOS)
            .padding(4).glassEffect()
        #endif
    }
}

private struct LibraryPhotos: View {
    let model: LibraryModel
    let window: PhotoWindow
    let navigation: GalleryNavigation
    @Binding var browse: LibraryBrowse
    @Binding var selecting: Bool
    let open: (ViewerRequest) -> Void

    var body: some View {
        if !window.grouping.showsPhotos {
            TimelineCards(model: model, window: window, navigation: navigation) { start in
                let next: Grouping = window.grouping == .years ? .months : .days
                navigation.jump(to: start, in: next)
                browse.grouping = next
            }
            .id(ObjectIdentifier(window))
        } else {
            WindowedPhotoGrid(
                model: model,
                window: window,
                selecting: selecting,
                beginSelection: { selecting = true },
                navigation: navigation,
                tap: { tile in
                    if selecting {
                        model.select(tile, selected: !tile.selected)
                    } else {
                        open(ViewerRequest(tile, navigation: navigation))
                    }
                }
            )
            .id(ownScrollView(window))
        }
    }
}

private extension LibraryPhotos {
    /// A lazy stack does not report which rows are in sight once other days take it over.
    func ownScrollView(_ window: PhotoWindow) -> PhotoWindow? {
        window.grouping == .all ? nil : window
    }
}

private struct EmptyLibrary: View {
    let model: LibraryModel

    var body: some View {
        GeometryReader { geometry in
            ScrollView {
                ContentUnavailableView {
                    Label("写真をここから見つけよう", systemImage: "photo.on.rectangle")
                } description: {
                    Text("Apple Photos の写真を表示するか、Immich に接続してください。")
                } actions: {
                    Button("Apple Photos を表示") { model.refresh(requestPermission: true) }
                        .buttonStyle(.borderedProminent)
                    Button("Immich に接続") { model.showSettings = true }.buttonStyle(.bordered)
                }.frame(minHeight: geometry.size.height)
            }
        }
    }
}

private struct LibrarySubtitle: ViewModifier {
    @ObservedObject var model: LibraryModel
    let navigation: GalleryNavigation

    func body(content: Content) -> some View {
        content.navigationSubtitle(subtitle)
    }

    /// The title is larger without a subtitle, so the line stays while the photos are being counted.
    private var subtitle: String {
        guard model.browser?.total != 0 || model.isBusy else { return "" }
        return navigation.day?.formatted(date: .long, time: .omitted) ?? model.galleryPhotoCount ?? " "
    }
}

struct LibraryBar: View {
    let model: LibraryModel
    let selecting: Bool
    let spec: () -> BrowserOptions?
    let open: (ViewerRequest) -> Void

    var body: some View {
        VStack(spacing: 8) {
            LibraryActivity(model: model)
            if selecting {
                GallerySelectionBar(model: model, spec: spec, open: open)
            }
        }
    }
}

struct LibraryActivity: View {
    @ObservedObject var model: LibraryModel
    @State private var showsProgress = false

    var body: some View {
        ZStack {
            if showsProgress, model.isBusy {
                HStack(spacing: 12) {
                    ProgressView().controlSize(.small)
                    LibraryProgressText(progress: model.progress, fallback: model.view?.status ?? "")
                        .font(.caption).lineLimit(2)
                    Button("停止") { model.stop() }.font(.caption.bold())
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
                .glassEffect()
            }
        }
        // Busy actions are disabled immediately. Fast writes finish before the feedback would appear.
        .task(id: model.isBusy) {
            showsProgress = false
            guard model.isBusy else { return }
            try? await Task.sleep(for: .milliseconds(150))
            if !Task.isCancelled, model.isBusy {
                showsProgress = true
            }
        }
    }
}
