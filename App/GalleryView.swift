import SuwopShell
import SwiftUI

#if os(macOS)
    typealias GalleryView = OpeningGallery
#else
    typealias GalleryView = InteractiveGallery
#endif

enum GallerySection: Hashable {
    case library, collections, search
}

extension FocusedValues {
    @Entry var gallerySection: Binding<GallerySection>?
}

struct LibraryCommands: Commands {
    @FocusedBinding(\.gallerySection) private var section

    var body: some Commands {
        CommandGroup(after: .textEditing) {
            Button("写真を検索") { section = .search }.keyboardShortcut("f").disabled(section == nil)
        }
        LibraryViewCommands()
    }
}

/// Does not observe the model: each published snapshot would build the tabs, toolbars and menus again.
/// The views and modifiers below follow what they display.
struct InteractiveGallery: View {
    let model: LibraryModel
    private let sceneID: String
    @State private var navigation: GalleryNavigation
    @State private var section = GallerySection.library
    @State private var browse: LibraryBrowse
    @State private var screen = UUID()
    @State private var viewer: ViewerRequest?
    @State private var sheet: GallerySheet?
    @State private var showsOrganization = false

    init(
        model: LibraryModel,
        sceneID: String = UUID().uuidString,
        navigation: @autoclosure () -> GalleryNavigation = GalleryNavigation()
    ) {
        self.model = model
        self.sceneID = sceneID
        _navigation = State(initialValue: navigation())
        _browse = State(initialValue: model.libraryBrowse)
    }

    #if SUWOP_VRT && os(iOS)
        init(organizationFixtureModel model: LibraryModel) {
            self.init(model: model)
            _section = State(initialValue: .collections)
            _showsOrganization = State(initialValue: true)
        }

        init(archiveFixtureModel model: LibraryModel, sceneID: String, initialViewer: AssetKey?) {
            let navigation = GalleryNavigation()
            self.init(model: model, sceneID: sceneID, navigation: navigation)
            _viewer = State(initialValue: initialViewer.map { ViewerRequest(key: $0, navigation: navigation) })
        }
    #endif

    private var selecting: Binding<Bool> {
        model.selecting(on: screen)
    }

    var body: some View {
        TabView(selection: $section) {
            Tab("ライブラリ", systemImage: "photo.on.rectangle", value: .library) {
                LibraryFollower(model: model, value: GalleryLibrary.Inputs.init) { inputs in
                    GalleryLibrary(
                        model: model,
                        navigation: navigation,
                        inputs: inputs,
                        browse: $browse,
                        selecting: selecting,
                        sheet: $sheet,
                        open: { viewer = $0 }
                    )
                }
            }
            Tab("コレクション", systemImage: "square.stack", value: .collections) {
                GalleryTab(selected: section == .collections) {
                    GalleryCollections(
                        model: model,
                        sceneID: sceneID,
                        presented: section == .collections,
                        showsOrganization: $showsOrganization
                    )
                }
            }
            Tab("検索", systemImage: "magnifyingglass", value: .search, role: .search) {
                GalleryTab(selected: section == .search) {
                    PhotoSearchView(
                        model: model,
                        sceneID: sceneID,
                        presented: section == .search,
                        selecting: selecting,
                        open: { viewer = $0 }
                    )
                }
            }
        }
        .tabViewSearchActivation(.searchTabSelection)
        .focusedSceneValue(\.gallerySection, $section)
        .focusedSceneValue(\.libraryBrowse, section == .library ? $browse : nil)
        .onChange(of: section) { _, _ in selecting.wrappedValue = false }
        .modifier(LibraryBrowsing(model: model, navigation: navigation, browse: $browse))
        .modifier(GalleryPresentations(model: model, sceneID: sceneID, sheet: $sheet))
        .photoViewer($viewer, model: model, sceneID: sceneID)
        .libraryErrorAlert(model)
    }
}

/// Every scene shows the same choice of photos and offers it in controls of its own.
private struct LibraryBrowsing: ViewModifier {
    @ObservedObject var model: LibraryModel
    let navigation: GalleryNavigation
    @Binding var browse: LibraryBrowse

    func body(content: Content) -> some View {
        content
            .onChange(of: browse) { previous, next in
                if next.sort == .name, next.grouping != .all {
                    browse.grouping = .all
                    return
                }
                if previous.grouping != next.grouping {
                    navigation.continue(in: next.grouping)
                }
                model.show(next)
            }
            .onChange(of: model.libraryBrowse) { _, shown in browse = shown }
    }
}

private struct GalleryPresentations: ViewModifier {
    @ObservedObject var model: LibraryModel
    let sceneID: String
    @Binding var sheet: GallerySheet?

    func body(content: Content) -> some View {
        history(library(content))
    }

    private func library(_ content: Content) -> some View {
        content
            .sheet(item: $sheet) { GallerySheetContent(model: model, sheet: $0, sceneID: sceneID) }
            .sheet(isPresented: $model.showSettings) { ConnectionView(model: model) }
            .sheet(isPresented: $model.showTransfers) { TransfersView(model: model) }
    }

    private func history(_ content: some View) -> some View {
        content
            .sheet(isPresented: $model.showAppleTrash) { AppleTrashView(model: model) }
            .sheet(isPresented: $model.showAppleVisibility) { AppleVisibilityView(model: model) }
            .sheet(isPresented: $model.showTrash) { TrashView(model: model) }
            .sheet(isPresented: $model.showEditPasteRecords) { EditPasteRecordsView(model: model) }
    }
}
