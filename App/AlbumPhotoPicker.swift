import SuwopShell
import SwiftUI

struct AlbumPhotoPicker: View {
    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    @Environment(\.dismiss) private var dismiss
    @State private var selected: Set<AssetKey> = []

    var body: some View {
        NavigationStack {
            AlbumGrid(model: model, key: key, candidates: true, selecting: true, selected: $selected) { _ in }
                .navigationTitle("写真を追加").inlineTitle()
                .navigationSubtitle(selected.isEmpty ? key.provider.title : "\(selected.count) 枚を選択")
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("キャンセル") { dismiss() } }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("追加") {
                            model.editAlbum(key, action: .add, keys: Array(selected))
                            dismiss()
                        }.disabled(selected.isEmpty || model.isBusy)
                    }
                }
                .task(id: model.catalogSeq) { await model.forgetStale(from: $selected, adding: true, album: key) }
        }
    }
}

extension LibraryModel {
    /// An album refuses all the photos when one of them has joined or left it in the meantime.
    func forgetStale(from chosen: Binding<Set<AssetKey>>, adding: Bool, album: AlbumKey) async {
        let asked = chosen.wrappedValue
        guard let query, !asked.isEmpty else { return }
        if let members = try? await query.members(of: album, among: asked), !Task.isCancelled {
            chosen.wrappedValue.subtract(adding ? members : asked.subtracting(members))
        }
        await forgetRemoved(from: chosen)
    }

    private func forgetRemoved(from chosen: Binding<Set<AssetKey>>) async {
        guard let query else { return }
        for key in await query.unshown(among: Array(chosen.wrappedValue)) {
            guard let reply = try? await query.assetRecord(.init(key: key)), !Task.isCancelled else { return }
            if reply.asset == nil {
                chosen.wrappedValue.remove(key)
            }
        }
    }
}

private extension LibraryQuery {
    /// Archived and offline photos are among these as well. An album can hold them.
    func unshown(among keys: [AssetKey]) async -> Set<AssetKey> {
        var unshown = Set(keys)
        for start in stride(from: 0, to: keys.count, by: 50) {
            let some = Array(keys[start ..< min(start + 50, keys.count)])
            await unshown.subtract((try? assetTiles(.init(keys: some)))?.map(\.key) ?? [])
        }
        return unshown
    }

    /// Nil while the album is being read again.
    func members(of album: AlbumKey, among keys: Set<AssetKey>) async throws -> Set<AssetKey>? {
        guard try await isKnown(album) else { return nil }
        var members = Set<AssetKey>()
        var after: Int64?
        repeat {
            let page = try await albumMembers(.init(after: after, key: album, limit: 512))
            members.formUnion(keys.intersection(page.map(\.key)))
            after = page.count == 512 ? page.last?.ordinal : nil
        } while after != nil && members.count < keys.count
        return try await isKnown(album) ? members : nil
    }

    private func isKnown(_ album: AlbumKey) async throws -> Bool {
        try await albums(.init(key: album, limit: 1)).first?.fullAccess == true
    }
}

/// Reads that answer in the order they were asked, until all of them are called off.
@MainActor final class OrderedReads {
    private var last: Task<Void, Never>?

    func add(_ read: @escaping @MainActor () async -> Void) {
        let previous = last
        last = Task {
            await withTaskCancellationHandler { await previous?.value } onCancel: { previous?.cancel() }
            if !Task.isCancelled {
                await read()
            }
        }
    }

    func cancel() {
        last?.cancel()
    }
}

struct AlbumGrid: View {
    private struct Shown: Hashable {
        let query: ObjectIdentifier?
        let browse: AlbumBrowse
    }

    @ObservedObject var model: LibraryModel
    let key: AlbumKey
    let candidates: Bool
    let selecting: Bool
    @Binding var selected: Set<AssetKey>
    var navigation: GalleryNavigation?
    var browse = AlbumBrowse()
    var show: (PhotoWindow) -> Void = { _ in }
    let open: (PhotoTile) -> Void
    @State private var photos = ListedPhotos()
    @State private var memberReads = OrderedReads()

    private var spec: BrowserOptions {
        candidates
            ? BrowserOptions(filter: .all, query: "", sort: .newest, source: .albumCandidates(key))
            : browse.options(in: key)
    }

    private func isSelected(_ tile: PhotoTile) -> Bool {
        selected.contains(tile.candidate ?? tile.preview.key)
    }

    private func choose(_ tiles: [PhotoTile], _ isSelected: Bool) {
        let single = tiles.filter { candidates || $0.memberCount == 1 }.compactMap(\.candidate)
        if isSelected {
            selected.formUnion(single)
        } else {
            selected.subtract(single)
        }
        for tile in tiles where !candidates && tile.memberCount != 1 && tile.candidate != nil {
            chooseMembers(of: tile, isSelected)
        }
    }

    /// Copies of one photo can be in the album more than once. They are chosen together.
    private func chooseMembers(of tile: PhotoTile, _ isSelected: Bool) {
        guard let query = model.query else { return }
        let seq = model.catalogSeq
        memberReads.add {
            do {
                var keys = Set<AssetKey>()
                var after: Int64?
                while true {
                    let page = try await query.albumMembers(.init(after: after, key: key, limit: 512, photoId: tile.id))
                    try Task.checkCancellation()
                    guard seq == model.catalogSeq else { return }
                    keys.formUnion(page.map(\.key))
                    guard page.count == 512 else { break }
                    after = page.last?.ordinal
                }
                if isSelected {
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
            if let window = photos.window {
                WindowedPhotoGrid(
                    model: model,
                    window: window,
                    selecting: selecting,
                    selected: isSelected,
                    select: choose,
                    navigation: navigation,
                    tap: { tile in
                        if selecting {
                            choose([tile], !isSelected(tile))
                        } else {
                            open(tile)
                        }
                    }
                )
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: Shown(query: model.query.map(ObjectIdentifier.init), browse: browse)) {
            await photos.follow(model, spec: spec)
            if !Task.isCancelled, let window = photos.window {
                show(window)
            }
        }
        .onChange(of: selecting) { _, _ in memberReads.cancel() }
        .onChange(of: browse.unordered) { _, _ in
            memberReads.cancel()
            selected.removeAll()
        }
        .onDisappear { memberReads.cancel() }
    }
}
