import SuwopShell
import SwiftUI

struct AlbumDetailView: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    var collection: StoredCollection?
    @State private var value: AlbumSummary?
    @State private var found: StoredCollection?
    @State private var viewer: ViewerRequest?
    @State private var navigation = GalleryNavigation()
    @State private var sceneID = UUID().uuidString
    @State private var selecting = false
    @State private var selected: Set<AssetKey> = []
    @State private var sheet: AlbumSheet?
    @State private var renaming = false
    @State private var deleting = false
    @State private var title = ""

    private var node: StoredCollection? {
        found ?? collection
    }

    var body: some View {
        content
            .navigationTitle(value?.title ?? "アルバム")
            .navigationSubtitle(value.map { "\(key.provider.title)・\($0.visibleCount.formatted()) 枚" } ?? "")
            .toolbar { toolbar }
            .safeAreaBar(edge: .bottom) { bar }
            .tabBarHidden(selecting)
            .photoViewer($viewer, model: model, sceneID: sceneID)
            .task(id: model.catalogSeq) {
                await model.reading { value = try await $0.albums(.init(key: key, limit: 1)).first }
            }
            .task(id: model.catalogSeq) { await model.reading { found = try await $0.collection(key) } }
            .task(id: model.catalogSeq) { await model.forgetStale(from: $selected, adding: false, album: key) }
            .sheet(item: $sheet) { sheet in
                Group {
                    switch sheet {
                    case .adding: AlbumPhotoPicker(model: model, key: key)
                    case .ordering: AlbumOrderingView(model: model, key: key)
                    case .moving: CollectionMoveView(model: model, key: key)
                    }
                }.libraryErrorAlert(model)
            }
            .alert("アルバム名を変更", isPresented: $renaming) {
                TextField("アルバム名", text: $title)
                Button("保存") { model.editAlbum(key, action: .rename, title: title) }
                Button("キャンセル", role: .cancel) {}
            }
            .confirmationDialog("アルバムを削除しますか？", isPresented: $deleting, titleVisibility: .visible) {
                Button("アルバムを削除", role: .destructive) { model.editAlbum(key, action: .delete) }
            } message: { Text("写真はライブラリに残ります。") }
    }

    @ViewBuilder private var content: some View {
        if let value, value.visibleCount > 0 {
            AlbumGrid(
                model: model,
                key: key,
                candidates: false,
                selecting: selecting,
                selected: $selected,
                navigation: navigation
            ) { tile in
                viewer = ViewerRequest(
                    key: tile.candidate ?? tile.preview.key, tile: tile, source: .album(key), navigation: navigation
                )
            }
        } else if value != nil {
            ContentUnavailableView {
                Label("写真がありません", systemImage: "rectangle.stack")
            } actions: {
                if value?.permissions.add == true {
                    Button("写真を追加") { sheet = .adding }.disabled(model.isBusy)
                }
            }
        } else {
            ContentUnavailableView {
                Label("アルバムを確認できません", systemImage: "folder")
            } actions: {
                Button("一覧を更新") { model.refreshAlbums(preservingError: false) }.disabled(model.isBusy)
            }
        }
    }

    private var bar: some View {
        VStack(spacing: 8) {
            LibraryActivity(model: model)
            if value?.fullAccess == false {
                HStack {
                    Text("変更する前に権限と保存先の再確認が必要です。").font(.subheadline)
                    Spacer()
                    Button("再確認") { model.refreshAlbums(preservingError: false) }.disabled(model.isBusy)
                }.padding(.horizontal, 16).padding(.vertical, 8)
            }
            if selecting {
                removal
            }
        }
    }

    private var removal: some View {
        HStack {
            Text("写真はライブラリに残ります。").font(.caption).foregroundStyle(.secondary)
            Spacer()
            Button("\(selected.count) 枚をアルバムから解除", role: .destructive) {
                model.editAlbum(key, action: .remove, keys: Array(selected))
                selecting = false
                selected.removeAll()
            }.disabled(selected.isEmpty || model.isBusy)
        }.padding(.horizontal, 20).padding(.vertical, 10)
    }

    @ToolbarContentBuilder private var toolbar: some ToolbarContent {
        if let value {
            ToolbarItem(placement: .primaryAction) {
                Button(selecting ? "キャンセル" : "選択") {
                    selecting.toggle()
                    selected.removeAll()
                }.disabled(!value.permissions.remove || model.isBusy || value.visibleCount == 0)
            }
            ToolbarItem(placement: .primaryAction) { actions(value) }
        }
    }

    private func actions(_ value: AlbumSummary) -> some View {
        Menu("アルバムの操作", systemImage: "ellipsis.circle") {
            Button("写真を追加", systemImage: "plus") { sheet = .adding }.disabled(!value.permissions.add)
            Button("名前を変更", systemImage: "pencil") {
                title = value.title
                renaming = true
            }.disabled(!value.permissions.rename)
            if let node {
                AlbumArrangement(model: model, node: node, order: { sheet = .ordering }, move: { sheet = .moving })
                    .disabled(!value.fullAccess)
                AlbumOrigin(node: node)
            }
            Divider()
            Button("アルバムを削除", systemImage: "trash", role: .destructive) { deleting = true }
                .disabled(!value.permissions.delete)
        }.disabled(model.isBusy)
    }
}

private enum AlbumSheet: Identifiable {
    case adding, ordering, moving

    var id: Self {
        self
    }
}
