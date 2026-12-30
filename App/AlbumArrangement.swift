import SuwopShell
import SwiftUI

struct AlbumArrangement: View {
    let model: LibraryModel
    let node: StoredCollection
    let order: () -> Void
    let move: () -> Void

    var body: some View {
        if node.abilities.contains(.reorderPhotos) {
            Button("写真の順序を変更", systemImage: "arrow.up.arrow.down", action: order)
                .accessibilityIdentifier("reorderAlbumPhotos")
        }
        if node.abilities.contains(.dateOrder) {
            Menu("撮影日時の順序", systemImage: "arrow.up.arrow.down") {
                ForEach(AlbumDateOrder.allCases, id: \.self) { order in
                    Toggle(order.title, isOn: chosen(order))
                }
            }.accessibilityIdentifier("albumDateOrder")
        }
        if node.abilities.contains(.move) {
            Button("フォルダーへ移動", systemImage: "folder", action: move)
        }
    }

    private func chosen(_ order: AlbumDateOrder) -> Binding<Bool> {
        Binding { node.dateOrder == order } set: { _ in
            guard node.dateOrder != order else { return }
            model.editCollection(
                provider: node.key.provider,
                edit: CollectionEdit(action: .setDateOrder, index: 0, key: node.key, order: order)
            )
        }
    }
}

struct AlbumOrigin: View {
    let node: StoredCollection

    var body: some View {
        if node.abilities.isEmpty, let explanation = node.explanation {
            Text(explanation)
        }
        if let url = node.externalUrl.flatMap(URL.init(string:)) {
            Link(destination: url) { Label("Immich でアルバムを開く", systemImage: "arrow.up.forward.square") }
        }
    }
}

extension AlbumDateOrder {
    var title: String {
        switch self {
        case .asc: "古い写真から"
        case .desc: "新しい写真から"
        }
    }
}

extension LibraryQuery {
    func collection(_ key: AlbumKey) async throws -> StoredCollection? {
        var levels: [String?] = [nil]
        while let level = levels.popLast() {
            var after: Int64?
            repeat {
                try Task.checkCancellation()
                let page = try await collectionPage(.init(
                    after: after,
                    limit: 200,
                    parent: level,
                    scope: .init(provider: key.provider, scope: key.scope)
                ))
                if let row = page.first(where: { $0.collection.key == key }) {
                    return row.collection
                }
                levels += page.filter { $0.collection.kind == .folder }.map(\.collection.key.albumID)
                after = page.count == 200 ? page.last?.ordinal : nil
            } while after != nil
        }
        return nil
    }
}
