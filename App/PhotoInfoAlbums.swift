import SuwopShell
import SwiftUI

@Observable @MainActor final class PhotoAlbumList {
    struct Request: Equatable {
        let keys: [AlbumKey]
        let limit: Int
        let catalog: Int64
    }

    private static let step = 20
    private(set) var limit = 5
    private(set) var rows: [AlbumSummary] = []
    private(set) var remaining = 0

    func showMore() {
        limit += Self.step
    }

    func read(_ keys: [AlbumKey], _ album: @MainActor (AlbumKey) async throws -> AlbumSummary?) async throws {
        let shown = keys.prefix(limit)
        var next: [AlbumSummary] = []
        for key in shown {
            if let row = try await album(key) {
                next.append(row)
            }
            try Task.checkCancellation()
        }
        rows = next
        remaining = keys.count - shown.count
    }
}

struct PhotoAlbumSection: View {
    let list: PhotoAlbumList

    var body: some View {
        if !list.rows.isEmpty || list.remaining > 0 {
            Section("アルバム") {
                ForEach(list.rows, id: \.key) { album in
                    NavigationLink(value: PhotoInfoPage.album(album.key)) {
                        Label {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(album.title)
                                Text(album.key.provider.title).font(.caption).foregroundStyle(.secondary)
                            }
                        } icon: {
                            Image(systemName: "rectangle.stack")
                        }
                    }
                    .accessibilityIdentifier("photoInfoAlbum")
                }
                if list.remaining > 0 {
                    Button("ほか \(list.remaining.formatted()) 件を表示") { list.showMore() }
                        .accessibilityIdentifier("photoInfoMoreAlbums")
                }
            }
        }
    }
}
