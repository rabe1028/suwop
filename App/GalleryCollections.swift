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
    @State private var arranging = false
    @AppStorage(CollectionArrangement.storageKey) private var arrangement = CollectionArrangement()

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 28) {
                    ForEach(arrangement.shown, id: \.self, content: section)
                    Button("コレクションの表示を変更", systemImage: "slider.horizontal.3") { arranging = true }
                        .buttonStyle(.bordered)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("arrangeCollections")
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
            .readsMoments($moments, of: model, shown: arrangement.shown)
            .task { model.refreshAlbums() }
            .sheet(isPresented: $creatingAlbum) { AlbumCreationView(model: model) }
            .sheet(isPresented: $arranging) { CollectionArrangementEditor(arrangement: $arrangement) }
        }
    }

    @ViewBuilder private func section(_ section: CollectionSection) -> some View {
        switch section {
        case .pins: PinnedSection(model: model, sceneID: sceneID)
        case .albums: AlbumsSection(model: model)
        case .people: PeopleSection(model: model, sceneID: sceneID)
        case .savedSearches: SavedSearchSection(model: model, sceneID: sceneID)
        case .days, .memories, .trips: moments(of: section)
        case .map: MapSection(model: model, sceneID: sceneID)
        case .kinds: KindsSection(model: model, sceneID: sceneID)
        case .recents: RecentPhotosSection(model: model, sceneID: sceneID)
        case .tools: ToolsSection(model: model, sceneID: sceneID, showsOrganization: $showsOrganization)
        }
    }

    @ViewBuilder private func moments(of section: CollectionSection) -> some View {
        if let kind = section.moments {
            MomentSection(model: model, kind: kind, moments: moments, sceneID: sceneID)
        }
    }
}
