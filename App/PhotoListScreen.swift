import SuwopShell
import SwiftUI

/// A screen that appears again keeps its window, and with it the place in the photos.
@Observable @MainActor final class ListedPhotos {
    struct Question: Equatable {
        private let reader: ObjectIdentifier?
        private let spec: Data?

        init(_ spec: BrowserOptions, reader: LibraryQuery?) {
            self.reader = reader.map(ObjectIdentifier.init)
            self.spec = try? Wire.encoder().encode(spec)
        }
    }

    private(set) var window: PhotoWindow?
    private var opened: Question?

    func follow(_ model: LibraryModel, spec: BrowserOptions) async {
        guard let query = model.query else {
            window?.close()
            window = nil
            opened = nil
            return
        }
        let question = Question(spec, reader: query)
        guard opened != question else { return }
        let next = model.makeWindow(.init(grouping: .all, spec: spec), reader: query)
        await next.open()
        if !Task.isCancelled {
            window = next
            opened = question
        }
    }
}

struct PhotoListScreen: View {
    @ObservedObject var model: LibraryModel
    let title: String
    let spec: BrowserOptions
    let sceneID: String
    /// Photos of a group can be withdrawn while it is on screen, and its title says something about them.
    var canBeWithdrawn = false
    @State private var photos = ListedPhotos()
    @State private var screen = UUID()
    @State private var navigation = GalleryNavigation()
    @State private var viewer: ViewerRequest?

    private var window: PhotoWindow? {
        photos.window
    }

    private var isWithdrawn: Bool {
        canBeWithdrawn && window?.layout?.total == 0
    }

    private var selection: Binding<Bool> {
        model.selecting(on: screen)
    }

    var body: some View {
        let selecting = selection.wrappedValue
        Group {
            if isWithdrawn {
                ScrollView { OrganizationUnavailableContent(title: "このグループを表示できません") }
            } else if let window {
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
        .navigationTitle(isWithdrawn ? "写真" : title)
        .navigationSubtitle(window?.layout.map { "\($0.total.formatted()) 枚" } ?? "")
        .toolbar {
            if !selecting {
                ToolbarItem(placement: .primaryAction) {
                    Button("スライドショー", systemImage: "play.rectangle", action: startSlideshow)
                        .accessibilityIdentifier("startSlideshow")
                        .disabled((window?.layout?.total ?? 0) == 0)
                }
            }
            GallerySelectionToolbar(model: model, window: { window }, selecting: selection)
        }
        .safeAreaBar(edge: .bottom) {
            LibraryBar(model: model, selecting: selecting, spec: { spec }, open: { viewer = $0 })
        }
        .tabBarHidden(selecting)
        .photoViewer($viewer, model: model, sceneID: sceneID)
        .task(id: ListedPhotos.Question(spec, reader: model.query)) { await photos.follow(model, spec: spec) }
        .onDisappear { selection.wrappedValue = false }
    }

    private func startSlideshow() {
        Task { viewer = await model.slideshow(ofEvery: spec) }
    }

    private func tap(_ tile: PhotoTile) {
        if selection.wrappedValue {
            model.select(tile, selected: !tile.selected)
        } else {
            viewer = ViewerRequest(tile, source: .matching(spec), navigation: navigation)
        }
    }
}
