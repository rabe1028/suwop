import SuwopShell
import SwiftUI

struct PhotoListScreen: View {
    @ObservedObject var model: LibraryModel
    let title: String
    let spec: BrowserOptions
    let sceneID: String
    @State private var window: PhotoWindow?
    /// A screen that appears again keeps its window, and with it the place in the photos.
    @State private var opened: ObjectIdentifier?
    @State private var screen = UUID()
    @State private var navigation = GalleryNavigation()
    @State private var viewer: ViewerRequest?

    private var selection: Binding<Bool> {
        model.selecting(on: screen)
    }

    var body: some View {
        let selecting = selection.wrappedValue
        Group {
            if let window {
                WindowedPhotoGrid(
                    model: model,
                    window: window,
                    selecting: selecting,
                    beginSelection: { selection.wrappedValue = true },
                    navigation: navigation,
                    tap: tap
                )
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .navigationTitle(title)
        .navigationSubtitle(window?.layout.map { "\($0.total.formatted()) 枚" } ?? "")
        .toolbar {
            if let window {
                GallerySelectionToolbar(model: model, window: { window }, selecting: selection)
            }
        }
        .safeAreaBar(edge: .bottom) { LibraryBar(model: model, selecting: selecting) }
        .tabBarHidden(selecting)
        .photoViewer($viewer, model: model, sceneID: sceneID)
        .task(id: model.query.map(ObjectIdentifier.init)) {
            guard let query = model.query, opened != ObjectIdentifier(query) else { return }
            let next = model.makeWindow(.init(grouping: .all, spec: spec), reader: query)
            await next.open()
            if !Task.isCancelled {
                window = next
                opened = ObjectIdentifier(query)
            }
        }
        .onDisappear { selection.wrappedValue = false }
    }

    private func tap(_ tile: PhotoTile) {
        if selection.wrappedValue {
            model.select(tile, selected: !tile.selected)
        } else {
            viewer = ViewerRequest(tile, source: .matching(spec), navigation: navigation)
        }
    }
}
