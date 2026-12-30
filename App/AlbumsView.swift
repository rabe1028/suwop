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
