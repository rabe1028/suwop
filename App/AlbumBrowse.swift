import SuwopShell
import SwiftUI

struct AlbumBrowse: Hashable {
    var conditions: [PhotoCondition] = []
    var query = ""
    var order = AlbumPhotoOrder.original

    var isNarrowed: Bool {
        !conditions.isEmpty || !query.isEmpty
    }

    /// The same photos in the order of the album.
    var unordered: Self {
        Self(conditions: conditions, query: query)
    }

    func options(in album: AlbumKey) -> BrowserOptions {
        let day = LocalDay()
        return BrowserOptions(
            albumOrder: order,
            conditions: PhotoConditions(conditions),
            filter: .all,
            query: query,
            referenceDay: day.number,
            sort: .newest,
            source: .album(album),
            timeZone: day.zone
        )
    }
}

extension AlbumPhotoOrder {
    var title: String {
        switch self {
        case .original: "アルバムの順"
        case .newest: "新しい順"
        case .oldest: "古い順"
        }
    }
}

extension AlbumListOrder {
    var title: String {
        switch self {
        case .original: "元の順"
        case .name: "名前順"
        }
    }
}

struct AlbumFilterMenu: View {
    let kinds: KindCounts
    @Binding var browse: AlbumBrowse
    @Binding var choosesConditions: Bool

    var body: some View {
        OnDemandMenu(
            title: "並べ替えと絞り込み",
            symbol: browse.conditions.isEmpty
                ? "line.3.horizontal.decrease" : "line.3.horizontal.decrease.circle.fill",
            id: "albumFilter"
        ) {
            [
                .section(AlbumPhotoOrder.allCases.map { .choice($0.title, $0, in: $browse.order) }),
                .section([everything] + conditions.states([.favorite, .edited])),
                .section(conditions.kinds),
                .section([
                    conditions.ratings,
                    .action("条件を選ぶ…", symbol: "line.3.horizontal.decrease", id: "chooseConditions") {
                        choosesConditions = true
                    },
                ]),
            ]
        }
    }

    private var conditions: ConditionEntries {
        ConditionEntries(counts: kinds, conditions: $browse.conditions)
    }

    private var everything: MenuEntry {
        .choice("すべて", symbol: "photo.on.rectangle", selected: browse.conditions.isEmpty) {
            browse.conditions = []
        }
    }
}

struct AlbumConditionsView: View {
    let model: LibraryModel
    let key: AlbumKey
    let total: Int64?
    @Binding var browse: AlbumBrowse

    var body: some View {
        PhotoConditionsView(
            model: model,
            spec: browse.options(in: key),
            total: total,
            conditions: $browse.conditions,
            offersWithoutAlbum: false,
            isFiltered: !browse.conditions.isEmpty,
            clear: { browse.conditions = [] },
            display: {
                Section("アルバムの表示") {
                    Picker("並べ替え", selection: $browse.order) {
                        ForEach(AlbumPhotoOrder.allCases, id: \.self) { Text($0.title).tag($0) }
                    }
                }
            }
        )
    }
}

/// Searches among the photos of one album. The photos follow shortly after the last letter.
struct AlbumSearch: ViewModifier {
    @Binding var query: String
    @State private var typed = ""

    func body(content: Content) -> some View {
        content
            .searchable(text: $typed, placement: placement, prompt: "アルバム内を検索")
            .task(id: typed) {
                let next = typed.trimmingCharacters(in: .whitespacesAndNewlines)
                if !next.isEmpty {
                    try? await Task.sleep(for: .milliseconds(150))
                }
                if !Task.isCancelled, next != query {
                    query = next
                }
            }
    }

    private var placement: SearchFieldPlacement {
        #if os(iOS)
            .navigationBarDrawer(displayMode: .automatic)
        #else
            .automatic
        #endif
    }
}
