import SuwopShell
import SwiftUI

struct AlbumCard: View {
    let model: LibraryModel
    let album: AlbumSummary

    var body: some View {
        NavigationLink {
            AlbumDetailView(model: model, key: album.key)
        } label: {
            CoverCard(model: model, cover: album.cover, title: album.title, detail: detail)
        }.buttonStyle(.plain)
    }

    private var detail: String {
        let count = "\(album.key.provider.title)・\(album.visibleCount.formatted()) 枚"
        return album.fullAccess ? count : count + "・再確認が必要"
    }
}

struct AlbumsScreen: View {
    @ObservedObject var model: LibraryModel
    @State private var pages = RowPages<AlbumSummary>(size: 60)

    var body: some View {
        ScrollView {
            ReadableGrid(narrowest: 150, spacing: 12, rowSpacing: 20) {
                ForEach(pages.rows, id: \.key) { AlbumCard(model: model, album: $0) }
                MoreRows(model: model, pages: pages, read: albumPage)
            }.padding(16)
        }
        .navigationTitle("アルバム")
        .inlineTitle()
        .albumRefresh(model)
        .task(id: model.catalogSeq) { await model.reload(pages, albumPage) }
    }
}

@MainActor func albumPage(
    _ query: LibraryQuery,
    after last: AlbumSummary?,
    limit: Int64
) async throws -> [AlbumSummary] {
    try await query.albums(.init(after: last?.cursor, limit: limit))
}

extension View {
    func albumRefresh(_ model: LibraryModel) -> some View {
        refreshable {
            model.refreshAlbums(preservingError: false)
            await model.untilSettled()
        }
    }
}
