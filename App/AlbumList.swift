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
        }
        .buttonStyle(.plain)
        .pinnable(.album(album.key), isEmpty: album.visibleCount == 0)
    }

    private var detail: String {
        let count = "\(album.key.provider.title)・\(album.visibleCount.formatted()) 枚"
        return album.fullAccess ? count : count + "・再確認が必要"
    }
}

struct AlbumsScreen: View {
    private struct Listing: Equatable {
        let order: AlbumListOrder
        let seq: Int64
    }

    static let orderSetting = "albumListOrder"
    @ObservedObject var model: LibraryModel
    @AppStorage(Self.orderSetting) private var order = AlbumListOrder.original
    @State private var pages = RowPages<AlbumSummary>(size: 60)

    var body: some View {
        ScrollView {
            ReadableGrid(narrowest: 150, spacing: 12, rowSpacing: 20) {
                ForEach(pages.rows, id: \.key) { AlbumCard(model: model, album: $0) }
                MoreRows(model: model, pages: pages, read: page)
            }.padding(16)
        }
        .navigationTitle("アルバム")
        .inlineTitle()
        .albumRefresh(model)
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                OnDemandMenu(title: "アルバムの並べ替え", symbol: "arrow.up.arrow.down", id: "albumListOrder", isAlone: true) {
                    AlbumListOrder.allCases.map { .choice($0.title, $0, in: $order) }
                }
            }
        }
        .task(id: Listing(order: order, seq: model.catalogSeq)) { await model.reload(pages, page) }
    }

    private func page(_ query: LibraryQuery, after last: AlbumSummary?, limit: Int64) async throws -> [AlbumSummary] {
        try await query.albums(.init(after: last?.cursor, limit: limit, sort: order))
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
