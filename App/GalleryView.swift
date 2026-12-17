import SuwopShell
import SwiftUI

struct GalleryView: View {
    @ObservedObject var model: LibraryModel
    private let sceneID: String
    @State private var showImport = false
    @State private var showImportHistory = false
    @State private var showProtected = false
    @State private var showImmichLocked = false
    @State private var showLiveReads = false
    @State private var showOrganization = false
    @State private var showImmichArchive = false
    @State private var tab = 0
    #if os(macOS)
        @State private var opening = GalleryOpening.waiting
    #endif
    @State private var filter: PhotoFilter = .all
    @State private var destination: GalleryDestinationKey?
    @State private var originalMatch: OriginalMatchFilter?
    @State private var sort: PhotoSort = .newest
    @State private var query = ""
    @State private var contentSearch = false
    @Environment(\.scenePhase) private var scenePhase
    @State private var selecting = false
    @State private var viewer: AssetKey?
    @State private var confirmIndex = false
    @State private var creatingAlbum = false
    @State private var confirmingShare = false
    @State private var transferDestination: TransferTarget?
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
            _viewer = State(initialValue: initialViewer)
        }
    #endif

    var body: some View {
        #if os(macOS)
            let phase = opening.next(model)
            Group {
                if phase == .waiting {
                    ProgressView()
                } else {
                    gallery
                }
            }
            .onChange(of: phase, initial: true) { _, value in opening = value }
            .task {
                // Keep Stop and settings reachable even if a provider stalls.
                guard phase != .ready else { return }
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
                if !Task.isCancelled, opening != .ready {
                    opening = .ready
                }
            }
        #else
            gallery
        #endif
    }

    private var showMenus: Bool {
        #if os(macOS)
            opening.next(model) == .ready
        #else
            true
        #endif
    }

    private var gallery: some View {
        presentedGallery
            .onChange(of: contentSearchVisible, initial: true) { _, visible in
                model.semanticSearch?.presentContentSearch(sceneID: sceneID, presented: visible)
            }
            .onAppear {
                model.semanticSearch?.presentContentSearch(sceneID: sceneID, presented: contentSearchVisible)
            }
            .onDisappear { model.semanticSearch?.presentContentSearch(sceneID: sceneID, presented: false) }
    }

    private var contentSearchVisible: Bool {
        scenePhase == .active && tab == 2 && contentSearch && model.semanticSearch != nil
    }

    private var presentedGallery: some View {
        #if os(iOS)
            content.fullScreenCover(item: $viewer) { PhotoViewer(model: model, key: $0, sceneID: sceneID) }
        #else
            content.sheet(item: $viewer) { PhotoViewer(model: model, key: $0, sceneID: sceneID) }
        #endif
    }

    private var browsingTabs: some View {
        TabView(selection: $tab) {
            library.tabItem { Label("ライブラリ", systemImage: "photo.on.rectangle") }.tag(0)
            GalleryTab(selected: tab == 1) {
                GalleryModelContent(model: model) { collections }
            }.tabItem { Label("コレクション", systemImage: "square.stack") }.tag(1)
            GalleryTab(selected: tab == 2) { searchContent }
                .tabItem { Label("検索", systemImage: "magnifyingglass") }.tag(2)
        }
        .onChange(of: timeline) { _, value in model.openGallery(value) }
        .onChange(of: query) { _, _ in updateBrowse() }
        .onChange(of: filter) { _, _ in updateBrowse() }
        .onChange(of: activeDestination) { _, _ in updateBrowse() }
        .onChange(of: originalMatch) { _, _ in updateBrowse() }
        .onChange(of: sort) { _, _ in
            if sort == .name {
                timeline = .all
            }
            updateBrowse()
        }
        .onChange(of: tab) { _, value in
            if value == 2 {
                filter = .all
            } else {
                query = ""
            }
        }
    }

    private var librarySheets: some View {
        GalleryTabs(
            state: .init(
                sceneID: sceneID,
                model: ObjectIdentifier(model),
                window: model.gallery.map(ObjectIdentifier.init),
                search: model.semanticSearch.map(ObjectIdentifier.init),
                destinations: model.galleryStorageChoices,
                pending: model.pendingAppleCount,
                loadingEmpty: model.browser?.total == 0 && model.isBusy,
                tab: tab,
                showMenus: showMenus,
                empty: model.browser?.total == 0,
                noMatches: model.gallery?.layout?.total == 0,
                contentSearch: contentSearch,
                creatingAlbum: creatingAlbum,
                showOrganization: showOrganization,
                selecting: selecting,
                filter: filter,
                destination: destination,
                originalMatch: originalMatch,
                sort: sort,
                query: query,
                density: density,
                timeline: timeline
            )
        ) { browsingTabs }.equatable()
            .sheet(isPresented: $model.showSettings) { ConnectionView(model: model) }
            .sheet(isPresented: $model.showTransfers) { TransfersView(model: model) }
            .sheet(isPresented: $model.showAppleTrash) { AppleTrashView(model: model) }
            .sheet(isPresented: $model.showAppleVisibility) { AppleVisibilityView(model: model) }
    }

    private var privacySheets: some View {
        librarySheets
            .sheet(isPresented: $showProtected) { ProtectedPhotosView(session: model.protection, sceneID: sceneID) }
            .sheet(isPresented: $showImmichArchive) {
                ImmichArchiveViewScreen(session: model.immichArchive, sceneID: sceneID)
            }
            .sheet(isPresented: $showImmichLocked) { ImmichLockedPhotosView(
                session: model.immichLocked,
                sceneID: sceneID
            ) }
            .sheet(isPresented: $showLiveReads) { liveReadsSheet }
    }

    private var liveReadsSheet: some View {
        NavigationStack {
            List {
                LivePlacementCleanupPanel(cleanup: model.view?.livePlacementCleanup) {
                    model.immichLocked.retryLivePlacementCleanup(captureID: $0)
                }
                OrdinaryLivePairImageCleanupPanel(session: model.ordinaryLivePairImages)
                OrdinaryLiveReadPanel(
                    ordinary: model.view?.ordinaryLiveActions ?? [],
                    progress: model.view?.ordinaryLiveProgress,
                    discover: { model.immichLocked.discoverOrdinaryLivePairs() },
                    cancel: { model.immichLocked.cancelOrdinaryLivePair(requestID: $0) },
                    refresh: { model.immichLocked.ordinaryLivePair(type: "refreshOrdinaryLivePair", parent: $0) },
                    play: { model.immichLocked.ordinaryLivePair(type: "playOrdinaryLivePair", parent: $0) },
                    cleanup: { model.immichLocked.cleanupOrdinaryLivePair(requestID: $0) }
                )
            }.navigationTitle("Live Photo の通常再生")
                .toolbar { Button("閉じる") { showLiveReads = false } }
        }
    }

    private var importSheets: some View {
        privacySheets
            .sheet(isPresented: $showImportHistory) {
                NavigationStack {
                    ImportHistoryView(
                        records: model.importHistory,
                        notices: model.view?.importNotices ?? [],
                        inspect: { model.inspectImport(id: $0) }
                    )
                    .safeAreaInset(edge: .bottom) { HistoryNavigation(model: model, family: .import) }
                    .task(id: model.catalogSeq) {
                        await model.readHistory(.import)
                    }
                    .toolbar { Button("閉じる") { showImportHistory = false } }
                }
            }
            .sheet(isPresented: $showImport) {
                ExternalImportView(stage: { urls, operation in
                    try await model.stageExternalImport(urls, operation: operation)
                }, discard: { operation in
                    await model.discardUnsubmittedImport(operation)
                }, submit: { operation, destination, items in
                    model.importExternalFiles(operation: operation, destination: destination, items: items)
                })
            }
            .sheet(isPresented: $model.showTrash) { TrashView(model: model) }
            .sheet(isPresented: $model.showEditPasteRecords) { EditPasteRecordsView(model: model) }
    }

    private var content: some View {
        importSheets
            .libraryErrorAlert(model)
            .confirmationDialog("原本をダウンロードして照合しますか？", isPresented: $confirmIndex, titleVisibility: .visible) {
                Button("原本を照合") { model.indexOriginals() }
            } message: { Text("iCloud・Amazon Photos 上の原本を取得する場合があります。元の写真は変更しません。") }
            .confirmationDialog(
                "選択した写真を転送",
                isPresented: Binding(
                    get: { transferDestination != nil },
                    set: {
                        if !$0 {
                            transferDestination = nil
                        }
                    }
                ),
                titleVisibility: .visible
            ) {
                if let target = transferDestination, let connection = target.connection {
                    Button("原本をコピー") { transferSelection(to: connection, intent: .copy) }
                    if target.acceptsMove {
                        Button("コピーして移動を準備") { transferSelection(to: connection, intent: .move) }
                    }
                }
            } message: {
                Text("コピー後も元の写真は残ります。移動は転送履歴で確認して完了します。")
            }
            .confirmationDialog("原本ファイルを共有", isPresented: $confirmingShare, titleVisibility: .visible) {
                Button("\(model.selection.photos) 件の原本を共有") { model.applySelection("share") }
                Button("現在の内容を共有") { model.applySelection("shareCurrentImages", ["removeLocation": .bool(false)]) }
                    .disabled(!model.selection.actions.contains(.shareCurrent))
                Button("位置情報を除いて共有") { model.applySelection("shareCurrentImages", ["removeLocation": .bool(true)]) }
                    .disabled(!model.selection.actions.contains(.shareCurrent))
            } message: { Text("元の形式で共有します。位置情報などのメタデータ、Live Photo の動画、RAW 原本を含みます。") }
    }

    private var searchContent: some View {
        VStack(spacing: 0) {
            Picker("検索方法", selection: $contentSearch) {
                Text("名前・日付").tag(false)
                Text("写真の内容").tag(true)
            }.pickerStyle(.segmented).padding(.horizontal)
            if contentSearch, let search = model.semanticSearch {
                SemanticSearchView(search: search, library: model) { viewer = $0 }
            } else {
                library
            }
        }
    }

    private var library: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if tab == 2 {
                    TextField("名前・撮影年月日を検索", text: $query)
                        .textFieldStyle(.roundedBorder).padding(.horizontal).padding(.bottom, 8)
                        .accessibilityIdentifier("photoSearch")
                }
                if !(model.browser?.total == 0) {
                    if showMenus {
                        controls
                    } else {
                        Color.clear.frame(height: 38)
                    }
                }
                if model.browser?.total == 0, !model.isBusy {
                    emptyLibrary
                } else {
                    if let window = model.gallery {
                        WindowedPhotoGrid(
                            model: model,
                            window: window,
                            density: density,
                            selecting: selecting,
                            beginSelection: { selecting = true },
                            tap: { tile in
                                if selecting {
                                    model.select(tile, selected: !tile.selected)
                                } else {
                                    viewer = tile.preview.key
                                }
                            }
                        )
                        .id(ObjectIdentifier(window))
                    } else {
                        ProgressView()
                    }
                }
                if showMenus || selecting {
                    footer
                } else {
                    Text(model.galleryPhotoCount ?? "").font(.caption).foregroundStyle(.secondary).padding(10)
                }
            }
            .navigationTitle(tab == 2 ? "検索" : filter == .all ? "ライブラリ" : filter.title)
            .toolbar {
                if selecting, showMenus {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("すべて選択") {
                            model.selectAll()
                        }.disabled(model.gallery?.layout?.total == 0)
                    }
                }
                if showMenus {
                    ToolbarItemGroup(placement: .primaryAction) {
                        Button(selecting ? "キャンセル" : "選択") {
                            selecting.toggle()
                            if !selecting {
                                model.clearGallerySelection()
                            }
                        }.accessibilityIdentifier("selectPhotos").disabled((model.browser?.total == 0))
                        optionsMenu
                    }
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

private extension GalleryView {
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
            Button("ファイルを取り込む…", systemImage: "square.and.arrow.down") { showImport = true }
                .modifier(DisabledWhileBusy(model: model))
            Button("一覧を更新", systemImage: "arrow.clockwise") { model.refresh(requestPermission: true) }
                .modifier(DisabledWhileBusy(model: model))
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

extension GalleryView {
    private func transferSelection(to destination: GalleryDestinationKey, intent: TransferIntent) {
        do {
            try model.applySelection("copy", [
                "destination": .from(destination),
                "intent": .from(intent),
                "now": .number(Date().timeIntervalSince1970),
            ])
            model.showTransfers = true
        } catch { model.errorMessage = error.userFacingMessage }
    }

    private var footer: some View {
        GalleryFooter(model: model) {
            if selecting {
                HStack {
                    Text("\(model.selection.photos) 件を選択").font(.subheadline)
                        .accessibilityIdentifier("gallerySelectionCount")
                    Spacer()
                    Menu {
                        Button("原本ファイルを共有", systemImage: "square.and.arrow.up") { confirmingShare = true }
                            .disabled(!model.selection.actions.contains(.share))
                        Menu("転送先を選択", systemImage: "arrow.left.arrow.right") {
                            ForEach(model.transferTargets.filter { $0.connection != nil }, id: \.connection) { target in
                                if let connection = target.connection {
                                    Button(model.contextualConnectionTitle(connection)) { transferDestination = target }
                                }
                            }
                        }.disabled(!model.canTransfer || !model.selection.actions.contains(.transfer))
                        Button("お気に入りに追加", systemImage: "heart") { model.applySelection(
                            "favorite",
                            ["value": .bool(true)]
                        ) }.disabled(!model.selection.actions.contains(.favorite))
                        Button("お気に入りから削除", systemImage: "heart.slash") { model.applySelection(
                            "favorite",
                            ["value": .bool(false)]
                        ) }.disabled(!model.selection.actions.contains(.favorite))
                        Button("Apple 側のすべてのコピーに編集をペースト", systemImage: "doc.on.clipboard") {
                            model.applySelection("pasteEdits")
                        }.disabled(!model.selection.actions.contains(.pasteEdits))
                        Button("選択した Apple 側のすべてのコピーを削除", role: .destructive) { model.applySelection("trashApple") }
                            .disabled(!model.selection.actions.contains(.trashApple))
                        Button("選択した Apple Photos のコピーを非表示") { model.applySelection("hideApple") }
                            .disabled(!model.selection.actions.contains(.hideApple))
                            .accessibilityIdentifier("hideSelectedApplePhotos")
                        Button("Immich のゴミ箱に移す", role: .destructive) { model.applySelection("trashImmich") }
                            .disabled(!model.selection.actions.contains(.trashImmich))
                        Button("選択を解除") { model.clearGallerySelection() }
                    } label: { Label("選択した写真の操作", systemImage: "ellipsis.circle") }
                        .disabled(!model.selection.actions.contains(.clear) || model.isBusy || model
                            .gallerySelectionPending)
                }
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
            query: query,
            sort: sort,
            timeZone: TimeZone.current.identifier
        ))
    }
}

private extension GalleryView {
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
            Button("取り込み・複製の記録", systemImage: "clock") { showImportHistory = true }
            Button("Apple Photos の削除と復元案内", systemImage: "trash") { model.showAppleTrash = true }
                .modifier(DisabledWhileBusy(model: model))
            Button("Apple Photos の非表示変更と再表示案内", systemImage: "eye.slash") {
                model.showAppleVisibility = true
            }.accessibilityIdentifier("appleVisibilityHistory")
            Button("このアプリで保護した写真", systemImage: "lock") { showProtected = true }
                .accessibilityIdentifier("protectedPhotosHistory")
            Button("Immich のアーカイブ変更記録", systemImage: "archivebox") { showImmichArchive = true }
                .accessibilityIdentifier("immichArchiveHistory")
            Button("Live Photo の通常再生", systemImage: "livephoto") { showLiveReads = true }
                .accessibilityIdentifier("ordinaryLivePairHistory")
            Button("Immich のロック写真", systemImage: "lock.rectangle") { showImmichLocked = true }
                .accessibilityIdentifier("immichLockedPhotosHistory")
            Button("Immich の最近削除した項目", systemImage: "trash") { model.showTrash = true }
                .modifier(DisabledWhileBusy(model: model))
            Button("編集のコピーと貼り付け結果", systemImage: "doc.on.clipboard") { model.showEditPasteRecords = true }
        }.accessibilityIdentifier("recordsMenu")
    }

    func collectionRow(_ value: PhotoFilter, count: Int64) -> some View {
        Button { query = ""
            destination = nil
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
