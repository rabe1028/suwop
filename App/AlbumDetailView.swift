import SuwopShell
import SwiftUI

struct AlbumDetailView: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    @State private var adding = false
    @State private var renaming = false
    @State private var deleting = false
    @State private var title = ""
    @State private var viewer: ViewerRequest?
    @State private var navigation = GalleryNavigation()
    @State private var sceneID = UUID().uuidString
    @State private var selecting = false
    @State private var selected: Set<AssetKey> = []
    @State private var ordering = false
    @State private var moving = false

    @State private var value: AlbumSummary?
    var collection: StoredCollection?

    private func readAlbum() async {
        guard let query = model.query else { return }
        do {
            let album = try await query.albums(.init(key: key, limit: 1)).first
            try Task.checkCancellation()
            value = album
        } catch {
            if !Task.isCancelled {
                model.errorMessage = error.userFacingMessage
            }
        }
    }

    var body: some View {
        presentation
            .task(id: model.catalogSeq) { await readAlbum() }
            .navigationTitle(value?.title ?? "アルバム")
            .sheet(isPresented: $adding) {
                AlbumPhotoPicker(model: model, key: key)
            }
            .sheet(isPresented: $ordering) { AlbumOrderingView(model: model, key: key) }
            .sheet(isPresented: $moving) { CollectionMoveView(model: model, key: key) }
            .onChange(of: model.catalogSeq) { selected.removeAll() }
            .alert("アルバム名を変更", isPresented: $renaming) {
                TextField("アルバム名", text: $title)
                Button("保存") { model.editAlbum(key, action: .rename, title: title) }
                Button("キャンセル", role: .cancel) {}
            }
            .confirmationDialog("アルバムを削除しますか？", isPresented: $deleting, titleVisibility: .visible) {
                Button("アルバムを削除", role: .destructive) { model.editAlbum(key, action: .delete) }
            } message: { Text("写真はライブラリに残ります。") }
    }

    private var presentation: some View {
        content.photoViewer($viewer, model: model, sceneID: sceneID)
    }

    private var content: some View {
        VStack(spacing: 12) {
            if let value {
                Text("\(key.provider.title)・\(value.visibleCount) 枚").foregroundStyle(.secondary)
                if let node = collection {
                    CollectionCapabilitiesView(model: model, node: node)
                }
                if !value.fullAccess {
                    Text("権限や保存先を再確認してからアルバムを変更してください。")
                    Button("アルバムを更新") { model.refreshAlbums(preservingError: false) }.disabled(model.isBusy)
                }
                HStack {
                    Button("写真を追加", systemImage: "plus") { adding = true }
                        .disabled(!value.permissions.add || model.isBusy)
                    Button(selecting ? "キャンセル" : "選択") {
                        selecting.toggle()
                        selected.removeAll()
                    }.disabled(!value.permissions.remove || model.isBusy || value.visibleCount == 0)
                    Menu("アルバムの操作") {
                        if collection?.abilities.contains(.reorderPhotos) == true {
                            Button("写真の順序を変更") { ordering = true }
                        }
                        if collection?.abilities.contains(.move) == true {
                            Button("フォルダーへ移動") { moving = true }
                        }
                        Button("名前を変更") { title = value.title
                            renaming = true
                        }
                        .disabled(!value.permissions.rename)
                        Button("アルバムを削除", role: .destructive) { deleting = true }
                            .disabled(!value.permissions.delete)
                    }.disabled(model.isBusy)
                }.buttonStyle(.bordered)
                if value.visibleCount == 0 {
                    ContentUnavailableView("写真がありません", systemImage: "rectangle.stack")
                }
                AlbumGrid(
                    model: model,
                    key: key,
                    candidates: false,
                    selecting: selecting,
                    selected: $selected,
                    navigation: navigation
                ) { tile in
                    viewer = ViewerRequest(tile, source: .album(key), navigation: navigation)
                }
                if selecting {
                    Button("\(selected.count) 枚をアルバムから解除", role: .destructive) {
                        model.editAlbum(key, action: .remove, keys: Array(selected))
                        selecting = false
                        selected.removeAll()
                    }.disabled(selected.isEmpty || model.isBusy)
                    Text("写真はライブラリに残ります。").font(.caption).foregroundStyle(.secondary)
                }
            } else {
                ContentUnavailableView("アルバムを確認できません", systemImage: "folder")
                Button("一覧を更新") { model.refreshAlbums(preservingError: false) }.disabled(model.isBusy)
            }
            if model.isBusy {
                ProgressView(model.status)
            }
        }.padding(.horizontal)
    }
}
