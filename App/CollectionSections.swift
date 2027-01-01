import SuwopShell
import SwiftUI

struct AlbumsSection: View {
    @ObservedObject var model: LibraryModel
    @State private var pages = RowPages<AlbumSummary>(size: 20)

    var body: some View {
        ScreenSection(title: "アルバム") {
            if !pages.rows.isEmpty {
                NavigationLink("すべて表示") { AlbumsScreen(model: model) }
                    .accessibilityIdentifier("allAlbums")
            }
        } content: {
            if pages.rows.isEmpty {
                Text("Apple Photos と Immich のアルバムをここに表示します。")
                    .font(.subheadline).foregroundStyle(.secondary)
            } else {
                ScrollView(.horizontal) {
                    HStack(alignment: .top, spacing: 12) {
                        ForEach(pages.rows, id: \.key) { AlbumCard(model: model, album: $0).frame(width: 150) }
                    }.scrollTargetLayout()
                }
                .scrollIndicators(.hidden)
                .scrollTargetBehavior(.viewAligned)
                .scrollClipDisabled()
            }
        }
        .task(id: model.catalogSeq) { await model.reload(pages, albumPage) }
    }
}

struct MapSection: View {
    let model: LibraryModel
    let sceneID: String

    var body: some View {
        ScreenSection("地図") {
            NavigationLink {
                PhotoMapScreen(model: model, sceneID: sceneID)
            } label: {
                PanelRow(title: "写真を地図で見る", symbol: "map")
            }
            .buttonStyle(.plain)
            .panel()
            .accessibilityIdentifier("photoMapCollection")
        }
    }
}

struct KindsSection: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String

    var body: some View {
        if !model.countedKinds.isEmpty {
            section
        }
    }

    private var section: some View {
        ScreenSection("種類") {
            ReadableGrid(narrowest: 150, limit: 280, spacing: 8, rowSpacing: 8) {
                ForEach(model.countedKinds, id: \.filter) { kind in
                    KindLink(model: model, kind: kind, sceneID: sceneID) {
                        MediaKindLabel(filter: kind.filter, count: kind.count)
                    }
                }
            }
        }
    }
}

struct KindLink<Label: View>: View {
    let model: LibraryModel
    let kind: SearchKind
    let sceneID: String
    @ViewBuilder let label: () -> Label

    var body: some View {
        NavigationLink {
            PhotoListScreen(
                model: model,
                title: kind.filter.title,
                spec: BrowserOptions(filter: kind.filter, query: "", sort: .newest),
                sceneID: sceneID
            )
        } label: {
            label()
        }
        .buttonStyle(.plain)
        .pinnable(.kind(kind.filter))
    }
}

extension LibraryModel {
    var countedKinds: [SearchKind] {
        guard let counts = browser else { return [] }
        let kinds: [(photos: Int64, filter: PhotoFilter)] = [
            (counts.favorites, .favorites), (counts.videos, .videos), (counts.live, .live), (counts.raw, .raw),
        ]
        return kinds.filter { $0.photos > 0 }.map { SearchKind(count: $0.photos, filter: $0.filter) }
    }
}

struct ToolsSection: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String
    @Binding var showsOrganization: Bool

    var body: some View {
        ScreenSection("整理") {
            VStack(spacing: 0) {
                Button { showsOrganization = true } label: {
                    PanelRow(title: "場所・思い出・重複コピー", symbol: "sparkle.magnifyingglass")
                }.accessibilityIdentifier("organizationCollection")
                Divider().padding(.leading, 54)
                NavigationLink {
                    CollectionBrowserView(model: model, provider: .apple, parent: nil)
                } label: {
                    PanelRow(title: "Apple Photos のフォルダーと順序", symbol: "folder")
                }.accessibilityIdentifier("collectionBrowser")
                Divider().padding(.leading, 54)
                Button { model.showAppleVisibility = true } label: {
                    PanelRow(title: "Apple Photos の非表示変更と再表示案内", symbol: "eye.slash")
                }.accessibilityIdentifier("appleVisibilityCollectionHistory")
                Divider().padding(.leading, 54)
                Button { model.showTrash = true } label: {
                    PanelRow(title: "Immich の最近削除した項目", symbol: "trash")
                }.modifier(DisabledWhileBusy(model: model))
            }
            .buttonStyle(.plain)
            .panel()
        }
    }
}
