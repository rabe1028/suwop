import SuwopShell
import SwiftUI

struct SearchResultHeader: View {
    private nonisolated static let space = "searchResultHeader"

    @ObservedObject var model: LibraryModel
    @Bindable var search: PhotoSearch
    let suggestions: SuggestionReads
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
            SearchCandidateRow(model: model, search: search, reads: suggestions)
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
                matches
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
                    SearchChip(title: album.title, count: album.visibleCount, symbol: "rectangle.stack", opens: true) {
                        openAlbum(album.key)
                    }
                }
                ForEach(answer.outline.choices(besides: answer.request.phrase.tokens)) { choice in
                    SearchChip(title: choice.condition.title, count: choice.count, symbol: choice.condition.symbol) {
                        search.narrow(by: .condition(choice.condition))
                    }
                }
                ForEach(answer.outline.periods, id: \.phrase) { period in
                    SearchChip(title: period.phrase, count: period.count, symbol: "calendar") {
                        search.narrow(by: period.phrase)
                    }
                }
            }.padding(.horizontal)
        }
        .scrollIndicators(.hidden)
    }

    private var matches: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline) {
                Text("一致した写真 \(total.formatted()) 枚").font(.headline)
                    .accessibilityAddTraits(.isHeader)
                    .accessibilityIdentifier("searchMatchCount")
                Spacer()
                order
            }
            if let fields = answer.outline.fields, !fields.isEmpty {
                Text("一致した内容：" + fields.map { "\($0.field.title) \($0.count.formatted())" }.joined(separator: "・"))
                    .font(.caption).foregroundStyle(.secondary)
                    .accessibilityIdentifier("searchMatchFields")
            }
        }.padding(.horizontal)
    }

    private var order: some View {
        Menu {
            Picker("並べ替え", selection: $search.sort) {
                ForEach(answer.request.phrase.sorts, id: \.self) { Text($0.title).tag($0) }
            }.pickerStyle(.inline)
        } label: { Label(answer.request.sort.title, systemImage: "arrow.up.arrow.down").font(.subheadline) }
            .fixedSize()
            .accessibilityLabel("並べ替え：\(answer.request.sort.title)")
            .accessibilityIdentifier("searchSort")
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
            ContentUnavailableView.search(text: answer.request.phrase.title)
            if let semantic = model.semanticSearch {
                ContentSearchPrompt(semantic: semantic, openAnalysis: openAnalysis).padding(.horizontal)
            }
        }
        .padding(.top, 40)
    }
}
