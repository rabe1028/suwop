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
        try await collections(.init(keys: [key])).first
    }
}
