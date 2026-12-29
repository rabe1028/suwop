import SuwopShell
import SwiftUI

#if os(macOS)
    typealias GalleryView = OpeningGallery
#else
    typealias GalleryView = InteractiveGallery
#endif

struct InteractiveGallery: View {
    @ObservedObject var model: LibraryModel
    private let sceneID: String
    @State private var sheet: GallerySheet?
    @State private var showOrganization = false
    @State private var tab = 0
    @State private var browse: LibraryBrowse
    @State private var screen = UUID()
    @State private var viewer: ViewerRequest?
    @State private var navigation = GalleryNavigation()
    @State private var confirmIndex = false

    init(model: LibraryModel, sceneID: String = UUID().uuidString) {
        self.model = model
        self.sceneID = sceneID
        _browse = State(initialValue: model.libraryBrowse)
    }

    #if SUWOP_VRT && os(iOS)
        init(organizationFixtureModel model: LibraryModel) {
            self.init(model: model)
            _tab = State(initialValue: 1)
            _showOrganization = State(initialValue: true)
        }

        init(archiveFixtureModel model: LibraryModel, sceneID: String, initialViewer: AssetKey?) {
            self.init(model: model, sceneID: sceneID)
            let navigation = GalleryNavigation()
            _navigation = State(initialValue: navigation)
            _viewer = State(initialValue: initialViewer.map { ViewerRequest(key: $0, navigation: navigation) })
        }
    #endif

    private var selecting: Binding<Bool> {
        model.selecting(on: screen)
    }

    var body: some View {
        content.photoViewer($viewer, model: model, sceneID: sceneID)
    }

    private var browsingTabs: some View {
        TabView(selection: $tab) {
            library.tabItem { Label("ライブラリ", systemImage: "photo.on.rectangle") }.tag(0)
            GalleryTab(selected: tab == 1) {
                GalleryCollections(
                    model: model,
                    sceneID: sceneID,
                    presented: tab == 1,
                    showsOrganization: $showOrganization
                )
            }.tabItem { Label("コレクション", systemImage: "square.stack") }.tag(1)
            GalleryTab(selected: tab == 2) {
                PhotoSearchView(
                    model: model,
                    sceneID: sceneID,
                    presented: tab == 2,
                    selecting: selecting,
                    open: { viewer = $0 }
                )
            }.tabItem { Label("検索", systemImage: "magnifyingglass") }.tag(2)
        }
        .onChange(of: tab) { _, _ in selecting.wrappedValue = false }
        .modifier(LibraryBrowsing(model: model, navigation: navigation, browse: $browse))
    }

    private var librarySheets: some View {
        GalleryTabs(
            state: .init(
                sceneID: sceneID,
                model: ObjectIdentifier(model),
                window: model.gallery.map(ObjectIdentifier.init),
                destinations: model.galleryStorageChoices,
                loadingEmpty: model.browser?.total == 0 && model.isBusy,
                tab: tab,
                empty: model.browser?.total == 0,
                noMatches: model.gallery?.layout?.total == 0,
                showOrganization: showOrganization,
                selecting: selecting.wrappedValue,
                browse: browse
            )
        ) { browsingTabs }.equatable()
            .sheet(item: $sheet) { GallerySheetContent(model: model, sheet: $0, sceneID: sceneID) }
            .sheet(isPresented: $model.showSettings) { ConnectionView(model: model) }
            .sheet(isPresented: $model.showTransfers) { TransfersView(model: model) }
            .sheet(isPresented: $model.showAppleTrash) { AppleTrashView(model: model) }
            .sheet(isPresented: $model.showAppleVisibility) { AppleVisibilityView(model: model) }
            .sheet(isPresented: $model.showTrash) { TrashView(model: model) }
            .sheet(isPresented: $model.showEditPasteRecords) { EditPasteRecordsView(model: model) }
    }

    private var content: some View {
        librarySheets
            .libraryErrorAlert(model)
            .confirmationDialog("原本をダウンロードして照合しますか？", isPresented: $confirmIndex, titleVisibility: .visible) {
                Button("原本を照合") { model.indexOriginals() }
            } message: {
                Text("""
                未照合の原本は \(model.pendingAppleCount.formatted()) 件です。\
                iCloud・Amazon Photos 上の原本を取得する場合があります。元の写真は変更しません。
                """)
            }
    }

    private var library: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if !(model.browser?.total == 0) {
                    controls
                }
                if model.browser?.total == 0, !model.isBusy {
                    emptyLibrary
                } else {
                    if let window = model.gallery {
                        if window.grouping.showsPhotos {
                            WindowedPhotoGrid(
                                model: model,
                                window: window,
                                selecting: selecting.wrappedValue,
                                beginSelection: { selecting.wrappedValue = true },
                                navigation: navigation,
                                tap: { tile in
                                    if selecting.wrappedValue {
                                        model.select(tile, selected: !tile.selected)
                                    } else {
                                        viewer = ViewerRequest(tile, navigation: navigation)
                                    }
                                }
                            )
                            .id(ObjectIdentifier(window))
                        } else {
                            TimelineCards(model: model, window: window, navigation: navigation) { start in
                                let next: Grouping = window.grouping == .years ? .months : .days
                                navigation.jump(to: start, in: next)
                                browse.grouping = next
                            }
                            .id(ObjectIdentifier(window))
                        }
                    } else {
                        ProgressView()
                    }
                }
                footer
            }
            .navigationTitle(browse.filter == .all ? "ライブラリ" : browse.filter.title)
            .toolbar {
                if browse.grouping.showsPhotos {
                    GallerySelectionToolbar(model: model, window: { model.gallery }, selecting: selecting)
                }
                if !isEmpty {
                    ToolbarItem(placement: .primaryAction) {
                        LibraryFilterMenu(model: model, destinations: model.galleryStorageChoices, browse: $browse)
                    }
                }
                ToolbarItem(placement: .primaryAction) {
                    LibraryOptionsMenu(
                        model: model,
                        isAlone: isEmpty,
                        sort: $browse.sort,
                        sheet: $sheet,
                        confirmsIndexing: $confirmIndex
                    )
                }
            }
        }
    }

    private var isEmpty: Bool {
        model.browser?.total == 0 && !model.isBusy
    }

    private var emptyLibrary: some View {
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

private extension InteractiveGallery {
    var controls: some View {
        Picker("日付別表示", selection: $browse.grouping) {
            ForEach(Grouping.timeline, id: \.self) { Text($0.title).tag($0) }
        }
        .pickerStyle(.segmented).labelsHidden().frame(maxWidth: 360)
        .disabled(browse.sort == .name)
        .padding(.horizontal).padding(.bottom, 10)
    }
}

extension InteractiveGallery {
    private var footer: some View {
        GalleryFooter(model: model) {
            if selecting.wrappedValue {
                GallerySelectionBar(model: model)
            } else if !(model.browser?.total == 0), let count = model.galleryPhotoCount {
                Text(count).font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

/// Every scene shows the same choice of photos and offers it in controls of its own.
private struct LibraryBrowsing: ViewModifier {
    @ObservedObject var model: LibraryModel
    let navigation: GalleryNavigation
    @Binding var browse: LibraryBrowse

    func body(content: Content) -> some View {
        content
            .onChange(of: browse) { previous, next in
                if next.sort == .name, next.grouping != .all {
                    browse.grouping = .all
                    return
                }
                if previous.grouping != next.grouping {
                    navigation.continue(in: next.grouping)
                }
                model.show(next)
            }
            .onChange(of: model.libraryBrowse) { _, shown in browse = shown }
    }
}
