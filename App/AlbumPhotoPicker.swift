import SuwopShell
import SwiftUI

struct AlbumPhotoPicker: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    @Environment(\.dismiss) private var dismiss
    @State private var selected: Set<AssetKey> = []

    var body: some View {
        NavigationStack {
            Group {
                VStack {
                    Text("\(key.provider.title) にある写真を追加します。")
                        .font(.caption).foregroundStyle(.secondary)
                    HStack {
                        Button("キャンセル", role: .cancel) { dismiss() }
                        Spacer()
                        Button("\(selected.count) 枚を追加") {
                            model.editAlbum(key, action: .add, keys: Array(selected))
                            dismiss()
                        }.disabled(selected.isEmpty || model.isBusy)
                    }.buttonStyle(.bordered)
                    AlbumGrid(model: model, key: key, candidates: true, selecting: true, selected: $selected) { _ in }
                }.padding(.horizontal)
            }.navigationTitle("写真を追加")
                .onChange(of: model.catalogSeq) { selected.removeAll() }
        }
    }
}

struct AlbumGrid: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    let candidates: Bool
    let selecting: Bool
    @Binding var selected: Set<AssetKey>
    var navigation: GalleryNavigation?
    let open: (PhotoTile) -> Void
    @State private var window: PhotoWindow?
    @State private var selectionRead: Task<Void, Never>?

    private func toggle(_ tile: PhotoTile) {
        guard let member = tile.candidate else { return }
        if candidates || tile.memberCount == 1 {
            if selected.contains(member) {
                selected.remove(member)
            } else {
                selected.insert(member)
            }
            return
        }
        guard let query = model.query else { return }
        let previous = selectionRead
        let seq = model.catalogSeq
        selectionRead = Task {
            await previous?.value
            do {
                var keys = Set<AssetKey>()
                var after: Int64?
                while true {
                    let page = try await query.albumMembers(.init(after: after, key: key, limit: 512, photoId: tile.id))
                    try Task.checkCancellation()
                    guard seq == model.catalogSeq, selecting else { return }
                    keys.formUnion(page.map(\.key))
                    guard page.count == 512 else { break }
                    after = page.last?.ordinal
                }
                if selected.isDisjoint(with: keys) {
                    selected.formUnion(keys)
                } else {
                    selected.subtract(keys)
                }
            } catch {
                if !Task.isCancelled {
                    model.errorMessage = error.userFacingMessage
                }
            }
        }
    }

    var body: some View {
        Group {
            if let window {
                WindowedPhotoGrid(
                    model: model,
                    window: window,
                    selecting: selecting,
                    selected: { tile in
                        selected.contains(tile.candidate ?? tile.preview.key)
                    },
                    navigation: navigation,
                    tap: { tile in
                        if !selecting {
                            open(tile)
                        } else {
                            toggle(tile)
                        }
                    }
                )
            } else {
                ProgressView()
            }
        }
        .task(id: model.query.map(ObjectIdentifier.init)) {
            guard let query = model.query else { return }
            let spec = BrowserOptions(
                filter: .all,
                query: "",
                sort: .newest,
                source: candidates ? .albumCandidates(key) : .album(key)
            )
            let grid = model.makeWindow(.init(grouping: .all, spec: spec), reader: query)
            window = grid
            await grid.reload()
        }
        .onDisappear { selectionRead?.cancel()
            window?.close()
        }
    }
}
