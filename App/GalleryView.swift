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
    @State private var filter: PhotoFilter = .all
    @State private var destination: GalleryDestinationKey?
    @State private var originalMatch: OriginalMatchFilter?
    @State private var sort: PhotoSort = .newest
    @State private var screen = UUID()
    @State private var viewer: ViewerRequest?
    @State private var navigation = GalleryNavigation()
    @State private var confirmIndex = false
    @State private var creatingAlbum = false
    @AppStorage("galleryDensity") private var density = 3
    @State private var timeline: Grouping = .all

    init(model: LibraryModel, sceneID: String = UUID().uuidString) {
        self.model = model
        self.sceneID = sceneID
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
                GalleryModelContent(model: model) { collections }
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
        .onChange(of: timeline) { _, value in
            navigation.continue(in: value)
            model.openGallery(value)
        }
        .onChange(of: filter) { _, _ in updateBrowse() }
        .onChange(of: activeDestination) { _, _ in updateBrowse() }
        .onChange(of: originalMatch) { _, _ in updateBrowse() }
        .onChange(of: sort) { _, _ in
            if sort == .name {
                timeline = .all
            }
            updateBrowse()
        }
        .onChange(of: tab) { _, _ in selecting.wrappedValue = false }
    }

    private var librarySheets: some View {
        GalleryTabs(
            state: .init(
                sceneID: sceneID,
                model: ObjectIdentifier(model),
                window: model.gallery.map(ObjectIdentifier.init),
                destinations: model.galleryStorageChoices,
                pending: model.pendingAppleCount,
                loadingEmpty: model.browser?.total == 0 && model.isBusy,
                tab: tab,
                empty: model.browser?.total == 0,
                noMatches: model.gallery?.layout?.total == 0,
                creatingAlbum: creatingAlbum,
                showOrganization: showOrganization,
                selecting: selecting.wrappedValue,
                filter: filter,
                destination: destination,
                originalMatch: originalMatch,
                sort: sort,
                density: density,
                timeline: timeline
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
            } message: { Text("iCloud・Amazon Photos 上の原本を取得する場合があります。元の写真は変更しません。") }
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
                                timeline = next
                            }
                            .id(ObjectIdentifier(window))
                        }
                    } else {
                        ProgressView()
                    }
                }
                footer
            }
            .navigationTitle(filter == .all ? "ライブラリ" : filter.title)
            .toolbar {
                if timeline.showsPhotos {
                    GallerySelectionToolbar(model: model, window: { model.gallery }, selecting: selecting)
                }
                ToolbarItem(placement: .primaryAction) {
                    optionsMenu
                }
            }
        }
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
        HStack {
            Menu {
                Menu("保存先") {
                    if destinations.isEmpty {
                        Button("接続設定を開く") { model.showSettings = true }
                    } else {
                        Picker("保存先", selection: destinationSelection) {
                            Text("すべての保存先").tag(GalleryDestinationKey?.none)
                            ForEach(model.galleryStorageChoices) { Text($0.title).tag(Optional($0.id)) }
                        }
                    }
                }
                Picker("表示", selection: $filter) {
                    ForEach(PhotoFilter.allCases, id: \.self) { Label($0.title, systemImage: $0.symbol).tag($0) }
                }
                Menu("原本の照合状態") {
                    Picker("原本の照合状態", selection: $originalMatch) {
                        Text("すべての照合状態").tag(OriginalMatchFilter?.none)
                        ForEach(OriginalMatchFilter.allCases, id: \.self) { Text($0.title).tag(Optional($0)) }
                    }
                }
            } label: {
                Label(filterTitle, systemImage: "line.3.horizontal.decrease")
            }
            .accessibilityIdentifier("galleryFilter")
            Spacer()
            Picker("日付別表示", selection: $timeline) {
                ForEach(Grouping.allCases, id: \.self) { Text($0.title).tag($0) }
            }.pickerStyle(.segmented).frame(maxWidth: 230).disabled(sort == .name)
        }.font(.subheadline).padding(.horizontal).padding(.bottom, 10)
    }

    var optionsMenu: some View {
        Menu {
            Picker("並べ替え", selection: $sort) {
                ForEach(PhotoSort.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            Picker("グリッド", selection: $density) {
                Text("大きく表示").tag(2)
                Text("標準").tag(3)
                Text("多く表示").tag(5)
            }
            Divider()
            Button("ファイルを取り込む…", systemImage: "square.and.arrow.down") { sheet = .importFiles }
                .modifier(DisabledWhileBusy(model: model))
            Button("一覧を更新", systemImage: "arrow.clockwise") { model.refresh(requestPermission: true) }
                .modifier(DisabledWhileBusy(model: model))
            Button("照合索引を共有…") { sheet = .sharedIndex }
                .disabled(model.libraryInfo?.appleAccess != .full)
                .modifier(DisabledWhileBusy(model: model))
            AutomaticIndexControls(index: model.automaticIndex, pending: model.pendingAppleCount)
            #if os(macOS)
                MacHintControls(model: model)
            #endif
            Button("未照合の原本を照合（\(model.pendingAppleCount) 件）") { confirmIndex = true }
                .disabled(model.pendingAppleCount == 0).modifier(DisabledWhileBusy(model: model))
            Button("転送履歴・移動確認", systemImage: "arrow.left.arrow.right") { model.showTransfers = true }
            recordsMenu
            Button("接続設定", systemImage: "gearshape") { model.showSettings = true }
                .modifier(DisabledWhileBusy(model: model))
        } label: { Label("表示と操作", systemImage: "ellipsis.circle") }
            .accessibilityIdentifier("galleryOptions")
        #if os(macOS)
            // Preserve the toolbar hit area without resolving the automatic menu style on first display.
            .menuStyle(.button)
        #endif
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

    private func updateBrowse() {
        model.browse(BrowserOptions(
            destination: activeDestination,
            filter: filter,
            originalMatch: originalMatch,
            query: "",
            sort: sort,
            timeZone: TimeZone.current.identifier
        ))
    }
}

private extension InteractiveGallery {
    var destinations: [GalleryDestination] {
        model.libraryInfo?.destinations ?? []
    }

    var activeDestination: GalleryDestinationKey? {
        guard let destination, destinations.contains(where: { $0.key == destination }) else { return nil }
        return destination
    }

    var destinationSelection: Binding<GalleryDestinationKey?> {
        Binding(get: { activeDestination }, set: { destination = $0 })
    }

    var filterTitle: String {
        if let selected = model.galleryStorageChoices.first(where: { $0.id == activeDestination }) {
            return selected.title
        }
        return originalMatch?.title ?? "絞り込み"
    }

    var collections: some View {
        NavigationStack {
            List {
                Section("ライブラリ") {
                    collectionRow(.all, count: model.browser?.total ?? 0)
                    collectionRow(.favorites, count: model.browser?.favorites ?? 0)
                }
                Section("メディアタイプ") {
                    collectionRow(.videos, count: model.browser?.videos ?? 0)
                    collectionRow(.live, count: model.browser?.live ?? 0)
                    collectionRow(.raw, count: model.browser?.raw ?? 0)
                }
                AlbumsSection(model: model, creating: $creatingAlbum)
                Section("整理") {
                    Button { showOrganization = true } label: {
                        Label("見つける：場所・思い出・重複コピー", systemImage: "sparkle.magnifyingglass")
                    }.accessibilityIdentifier("organizationCollection")
                    Button("Apple Photos の非表示変更と再表示案内", systemImage: "eye.slash") {
                        model.showAppleVisibility = true
                    }.accessibilityIdentifier("appleVisibilityCollectionHistory")
                    Button("Immich の最近削除した項目", systemImage: "trash") { model.showTrash = true }
                        .modifier(DisabledWhileBusy(model: model))
                }
            }.navigationTitle("コレクション")
                .navigationDestination(isPresented: $showOrganization) {
                    OrganizationBrowserView(model: model, sceneID: sceneID)
                }
                .onChange(of: showOrganization) { _, presented in
                    if !presented {
                        model.endOrganizationBrowse()
                    }
                }
                .onChange(of: tab) { _, value in
                    if value != 1 {
                        showOrganization = false
                    }
                }
                .task { model.refreshAlbums() }
                .sheet(isPresented: $creatingAlbum) { AlbumCreationView(model: model) }
        }
    }

    private var recordsMenu: some View {
        Menu("記録と案内", systemImage: "clock.arrow.circlepath") {
            Button("取り込み・複製の記録", systemImage: "clock") { sheet = .importHistory }
            Button("Apple Photos の削除と復元案内", systemImage: "trash") { model.showAppleTrash = true }
                .modifier(DisabledWhileBusy(model: model))
            Button("Apple Photos の非表示変更と再表示案内", systemImage: "eye.slash") {
                model.showAppleVisibility = true
            }.accessibilityIdentifier("appleVisibilityHistory")
            Button("このアプリで保護した写真", systemImage: "lock") { sheet = .protected }
                .accessibilityIdentifier("protectedPhotosHistory")
            Button("Immich のアーカイブ変更記録", systemImage: "archivebox") { sheet = .immichArchive }
                .accessibilityIdentifier("immichArchiveHistory")
            Button("Live Photo の通常再生", systemImage: "livephoto") { sheet = .liveReads }
                .accessibilityIdentifier("ordinaryLivePairHistory")
            Button("Immich のロック写真", systemImage: "lock.rectangle") { sheet = .immichLocked }
                .accessibilityIdentifier("immichLockedPhotosHistory")
            Button("Immich の最近削除した項目", systemImage: "trash") { model.showTrash = true }
                .modifier(DisabledWhileBusy(model: model))
            Button("編集のコピーと貼り付け結果", systemImage: "doc.on.clipboard") { model.showEditPasteRecords = true }
        }.accessibilityIdentifier("recordsMenu")
    }

    func collectionRow(_ value: PhotoFilter, count: Int64) -> some View {
        Button { destination = nil
            originalMatch = nil
            filter = value
            tab = 0
        } label: {
            HStack { Label(value.title, systemImage: value.symbol)
                Spacer()
                Text(count.formatted()).foregroundStyle(.secondary)
                Image(systemName: "chevron.right").font(.caption).foregroundStyle(.secondary)
            }
        }.foregroundStyle(.primary)
    }
}
