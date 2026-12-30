import SuwopShell
import SwiftUI

struct SearchResultHeader: View {
    private nonisolated static let space = "searchResultHeader"

    @ObservedObject var model: LibraryModel
    let search: PhotoSearch
    let answer: PhotoSearch.Answer
    let metrics: PhotoGridMetrics
    let navigation: GalleryNavigation
    let show: (CGFloat) -> Void
    let selecting: Bool
    let beginSelection: () -> Void
    let openRelated: (PhotoTile) -> Void
    let openAlbum: (AlbumKey) -> Void
    let openAnalysis: () -> Void
    @AppStorage(PhotoFraming.setting) private var framing = PhotoFraming.square
    @State private var expanded = false
    @State private var firstRow: CGFloat = 0

    private var total: Int64 {
        answer.window?.layout?.total ?? 0
    }

    private var foundNothing: Bool {
        total == 0 && search.related.isEmpty && !search.relating
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if total > 0 || !answer.outline.albums.isEmpty {
                refinements
            }
            if search.relating || !search.related.isEmpty {
                relatedPhotos
            }
            if let failure = search.relatedFailure {
                Text(failure).font(.caption).foregroundStyle(.secondary).padding(.horizontal)
            }
            if total > 0 {
                Text("一致した写真 \(total.formatted()) 枚").font(.headline).padding(.horizontal)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("searchMatchCount")
            }
            if foundNothing {
                nothingFound
            }
        }
        .padding(.vertical, 8)
        .coordinateSpace(.named(Self.space))
        .onChange(of: answer.request) { _, _ in expanded = false }
        .onChange(of: navigation.destination) { _, _ in returnToRelatedPhoto() }
    }

    private func returnToRelatedPhoto() {
        guard let destination = navigation.destination else { return }
        if let place = shownRelated.firstIndex(where: { $0.id == destination.cursor.id }) {
            show(firstRow + CGFloat(place / metrics.columns) * metrics.stride)
        }
        navigation.arrived()
    }

    private var shownRelated: ArraySlice<PhotoTile> {
        search.related.prefix(expanded || total == 0 ? search.related.count : preview)
    }

    private var refinements: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(answer.outline.albums, id: \.key) { album in
                    chip(album.title, count: album.visibleCount, symbol: "rectangle.stack") { openAlbum(album.key) }
                }
                ForEach(answer.outline.kinds, id: \.filter) { kind in
                    chip(kind.filter.title, count: kind.count, symbol: kind.filter.symbol) {
                        search.narrow(by: kind.filter.title)
                    }
                }
                ForEach(answer.outline.periods, id: \.phrase) { period in
                    chip(period.phrase, count: period.count, symbol: "calendar") { search.narrow(by: period.phrase) }
                }
            }.padding(.horizontal)
        }
        .scrollIndicators(.hidden)
    }

    private func chip(_ title: String, count: Int64, symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label {
                Text("\(Text(verbatim: title))  \(Text(count.formatted()).foregroundStyle(.secondary))")
            } icon: { Image(systemName: symbol) }
        }
        .buttonStyle(.bordered).buttonBorderShape(.capsule).font(.subheadline).tint(.primary)
    }

    private var relatedPhotos: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text("内容が近い写真").font(.headline).accessibilityAddTraits(.isHeader)
                if search.relating {
                    ProgressView().controlSize(.small).accessibilityLabel("内容が近い写真を検索中")
                }
                Spacer()
                if total > 0, search.related.count > preview {
                    Button(expanded ? "一部を表示" : "すべて表示") { expanded.toggle() }.font(.subheadline)
                }
            }.padding(.horizontal)
            LazyVGrid(columns: columns, spacing: PhotoGridMetrics.spacing) {
                ForEach(shownRelated) { tile in
                    PhotoTileButton(
                        model: model,
                        tile: tile,
                        framing: framing,
                        selected: tile.selected,
                        selecting: selecting,
                        related: true,
                        beginSelection: beginSelection,
                        tap: openRelated
                    ).frame(width: metrics.edge, height: metrics.edge)
                }
                if search.related.isEmpty {
                    ForEach(0 ..< preview, id: \.self) { _ in
                        PhotoPlaceholder().frame(width: metrics.edge, height: metrics.edge)
                    }
                }
            }
            .disabled(!search.relatedIsCurrent)
            .onGeometryChange(for: CGFloat.self) { $0.frame(in: .named(Self.space)).minY } action: { firstRow = $0 }
        }
    }

    private var preview: Int {
        metrics.columns * 2
    }

    private var columns: [GridItem] {
        Array(
            repeating: GridItem(.fixed(metrics.edge), spacing: PhotoGridMetrics.spacing), count: metrics.columns
        )
    }

    private var nothingFound: some View {
        VStack(spacing: 24) {
            ContentUnavailableView.search(text: answer.request.text)
            if let semantic = model.semanticSearch {
                ContentSearchPrompt(semantic: semantic, openAnalysis: openAnalysis).padding(.horizontal)
            }
        }
        .padding(.top, 40)
    }
}
