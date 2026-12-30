import SuwopShell
import SwiftUI

struct GalleryCollections: View {
    @ObservedObject var model: LibraryModel
    let sceneID: String
    /// Whether this tab is in front. A tab stays mounted once visited.
    let presented: Bool
    @Binding var showsOrganization: Bool
    @State private var creatingAlbum = false
    @State private var moments = Moments()
    @State private var pages = RowPages<AlbumSummary>(size: 20)

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 28) {
                    MomentSection(model: model, kind: .days, moments: moments, sceneID: sceneID)
                    albums
                    PeopleSection(model: model, sceneID: sceneID)
                    MomentSection(model: model, kind: .memories, moments: moments, sceneID: sceneID)
                    MomentSection(model: model, kind: .trips, moments: moments, sceneID: sceneID)
                    if !kinds.isEmpty {
                        mediaKinds
                    }
                    tools
                }.padding(16)
            }
            .navigationTitle("コレクション")
            .leadingTitle()
            .toolbar {
                ToolbarItem(placement: .primaryAction) {
                    Button("アルバムを作成", systemImage: "plus") { creatingAlbum = true }
                        .disabled(model.isBusy).accessibilityIdentifier("createAlbum")
                }
                #if os(macOS)
                    ToolbarItem(placement: .primaryAction) {
                        Button("アルバムを更新", systemImage: "arrow.clockwise") {
                            model.refreshAlbums(preservingError: false)
                        }.disabled(model.isBusy)
                    }
                #endif
            }
            .albumRefresh(model)
            .navigationDestination(isPresented: $showsOrganization) {
                OrganizationBrowserView(model: model, sceneID: sceneID)
            }
            .onChange(of: showsOrganization) { _, presented in
                if !presented {
                    model.endOrganizationBrowse()
                }
            }
            .onChange(of: presented) { _, presented in
                if !presented {
                    showsOrganization = false
                }
            }
            .readsMoments($moments, of: model)
            .task { model.refreshAlbums() }
            .task(id: model.catalogSeq) { await model.reload(pages, albumPage) }
            .sheet(isPresented: $creatingAlbum) { AlbumCreationView(model: model) }
        }
    }

    private var albums: some View {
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
    }

    private var mediaKinds: some View {
        ScreenSection("種類") {
            ReadableGrid(narrowest: 150, limit: 280, spacing: 8, rowSpacing: 8) {
                ForEach(kinds, id: \.filter) { kind in
                    NavigationLink {
                        PhotoListScreen(
                            model: model,
                            title: kind.filter.title,
                            spec: BrowserOptions(filter: kind.filter, query: "", sort: .newest),
                            sceneID: sceneID
                        )
                    } label: {
                        MediaKindLabel(filter: kind.filter, count: kind.count)
                    }.buttonStyle(.plain)
                }
            }
        }
    }

    private var kinds: [SearchKind] {
        guard let counts = model.browser else { return [] }
        let kinds: [(photos: Int64, filter: PhotoFilter)] = [
            (counts.favorites, .favorites), (counts.videos, .videos), (counts.live, .live), (counts.raw, .raw),
        ]
        return kinds.filter { $0.photos > 0 }.map { SearchKind(count: $0.photos, filter: $0.filter) }
    }

    private var tools: some View {
        ScreenSection("整理") {
            VStack(spacing: 0) {
                NavigationLink {
                    PhotoMapScreen(model: model, sceneID: sceneID)
                } label: {
                    PanelRow(title: "写真を地図で見る", symbol: "map")
                }.accessibilityIdentifier("photoMapCollection")
                Divider().padding(.leading, 54)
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
