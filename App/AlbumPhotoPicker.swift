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
    let open: (AssetKey) -> Void
    @State private var window: PhotoWindow?
    @State private var selectionRead: Task<Void, Never>?

    private func toggle(_ tile: PhotoTile) {
        guard let member = tile.candidate, let limit = model.libraryInfo?.actionLimit else { return }
        if candidates || tile.memberCount == 1 {
            if selected.contains(member) {
                selected.remove(member)
            } else if selected.count < limit {
                selected.insert(member)
            } else {
                model.errorMessage = "一度に選択できるのは \(limit) 件までです。"
            }
            return
        }
        guard let query = model.query else { return }
        let previous = selectionRead
        let seq = model.catalogSeq
        selectionRead = Task {
            await previous?.value
            do {
                let page = try await query.albumMembers(.init(key: key, limit: 512, photoId: tile.id))
                try Task.checkCancellation()
                guard seq == model.catalogSeq, selecting else { return }
                let keys = Set(page.map(\.key))
                if selected.isDisjoint(with: keys) {
                    guard selected.count + keys.count <= limit else {
                        model.errorMessage = "一度に選択できるのは \(limit) 件までです。"
                        return
                    }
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
                    tap: { tile in
                        let key = tile.candidate ?? tile.preview.key
                        if !selecting {
                            open(key)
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
