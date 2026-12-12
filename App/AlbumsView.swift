import SuwopShell
import SwiftUI

struct AlbumsSection: View {
    @ObservedObject var model: LibraryModel
    @Binding var creating: Bool
    @State private var after: AlbumCursor?

    var body: some View {
        Section("アルバム") {
            Button("アルバムを作成", systemImage: "folder.badge.plus") { creating = true }
                .disabled(model.isBusy).accessibilityIdentifier("createAlbum")
            Button("アルバムを更新", systemImage: "arrow.clockwise") { model.refreshAlbums(preservingError: false) }
                .disabled(model.isBusy)
            NavigationLink("Apple Photos のフォルダーと順序") {
                CollectionBrowserView(model: model, provider: .apple, parent: nil)
            }.accessibilityIdentifier("collectionBrowser")
            ForEach(model.albums, id: \.key) { value in
                NavigationLink {
                    AlbumDetailView(model: model, key: value.key)
                } label: {
                    VStack(alignment: .leading) {
                        Text(value.title)
                        Text(
                            "\(value.key.provider.title)・\(value.visibleCount) 枚\(value.fullAccess ? "" : "・再確認が必要")"
                        )
                        .font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            if after != nil {
                Button("最初に戻る") { after = nil }
            }
            if model.albums.count == 100 {
                Button("次のアルバム") { after = model.albums.last?.cursor }
            }
            if model.albums.isEmpty {
                Text("作成したアルバムを保存先ごとに表示します。")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }.task(id: "\(model.catalogSeq)-\(after?.scope ?? -1)-\(after?.ordinal ?? -1)") {
            await model.readAlbums(after: after)
        }
    }
}

struct AlbumCreationView: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var provider: Provider = .apple

    var body: some View {
        NavigationStack {
            Form {
                TextField("アルバム名", text: $title).accessibilityIdentifier("albumTitle")
                Picker("保存先", selection: $provider) {
                    ForEach(Provider.allCases.filter { $0 != .amazon }, id: \.self) { Text($0.title).tag($0) }
                }
                Button("作成") {
                    model.createAlbum(provider: provider, title: title)
                    dismiss()
                }.disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || model.isBusy)
                Button("キャンセル", role: .cancel) { dismiss() }
            }.navigationTitle("新規アルバム")
        }
    }
}

struct AlbumDetailView: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    @State private var adding = false
    @State private var renaming = false
    @State private var deleting = false
    @State private var title = ""
    @State private var viewer: AssetKey?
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
        #if os(iOS)
            content.fullScreenCover(item: $viewer) { PhotoViewer(model: model, key: $0, collection: key) }
        #else
            content.sheet(item: $viewer) { PhotoViewer(model: model, key: $0, collection: key) }
        #endif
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
                AlbumGrid(model: model, key: key, candidates: false, selecting: selecting, selected: $selected) {
                    viewer = $0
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
