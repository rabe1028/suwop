import SuwopShell
import SwiftUI

/// Scenes show the same library, but each has its own width and scroll position.
/// The first one draws the window of the model, and any other reads the same photos into its own.
struct SceneGallery<Content: View>: View {
    let model: LibraryModel
    let shared: PhotoWindow?
    @ViewBuilder let content: (PhotoWindow) -> Content
    @State private var own: PhotoWindow?
    @State private var unread = PhotoWindow.unread()
    @State private var scene = UUID()

    var body: some View {
        content(window ?? unread)
            .onAppear(perform: claim)
            .onDisappear {
                if model.galleryScene == scene {
                    model.galleryScene = nil
                }
            }
            .task(id: shared) { await follow() }
    }

    private var window: PhotoWindow? {
        guard let shared else { return nil }
        return own ?? (model.galleryScene ?? scene == scene ? shared : nil)
    }

    private func claim() {
        if model.galleryScene == nil {
            model.galleryScene = scene
        }
    }

    private func follow() async {
        claim()
        guard model.galleryScene != scene, let shared, let query = model.query else {
            return replaceOwn(with: nil)
        }
        let next = model.makeWindow(GalleryLayout(grouping: shared.grouping, spec: shared.spec), reader: query)
        await next.open()
        if !Task.isCancelled {
            next.resize((own ?? unread).width)
            replaceOwn(with: next)
        }
    }

    private func replaceOwn(with next: PhotoWindow?) {
        own?.close()
        own = next
    }
}
