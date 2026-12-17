import Photos
import SuwopShell
import SwiftUI

/// A shell snapshot (e.g. the start of a single native write) is not a
/// reason to rebuild the navigation stacks, menus and sheets. Keep the
/// common unselected library stable. The window, status and busy actions
/// subscribe directly to the data they display.
struct GalleryTabs<Content: View>: View, Equatable {
    struct State: Equatable {
        let sceneID: String
        let model: ObjectIdentifier
        let window: ObjectIdentifier?
        let search: ObjectIdentifier?
        let destinations: [GalleryStorageChoice]
        let pending: Int64
        let loadingEmpty: Bool
        let tab: Int
        let showMenus: Bool
        let empty: Bool
        let noMatches: Bool
        let contentSearch: Bool
        let creatingAlbum: Bool
        let showOrganization: Bool
        let selecting: Bool
        let filter: PhotoFilter
        let destination: GalleryDestinationKey?
        let originalMatch: OriginalMatchFilter?
        let sort: PhotoSort
        let query: String
        let density: Int
        let timeline: Grouping
    }

    let state: State
    @ViewBuilder let content: () -> Content

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.state == rhs.state
    }

    var body: some View {
        content()
    }
}

struct DisabledWhileBusy: ViewModifier {
    @ObservedObject var model: LibraryModel

    func body(content: Content) -> some View {
        content.disabled(model.isBusy)
    }
}

/// Collections and selection depend on fast-changing counts and actions.
/// Observe the full model there rather than rebuilding every toolbar.
struct GalleryModelContent<Content: View>: View {
    @ObservedObject var model: LibraryModel
    @ViewBuilder let content: () -> Content

    var body: some View {
        content()
    }
}

struct GalleryFooter<Content: View>: View {
    @ObservedObject var model: LibraryModel
    @ViewBuilder let content: () -> Content
    @State private var showingProgress = false

    var body: some View {
        VStack(spacing: 4) {
            content()
            if showingProgress, model.isBusy {
                HStack { ProgressView().controlSize(.small)
                    LibraryProgressText(progress: model.progress, fallback: model.view?.status ?? "")
                        .font(.caption).lineLimit(2)
                    Button("停止") { model.stop() }
                }
            }
        }.padding(10)
            // Keep the grid height stable for fast writes. Busy actions
            // are disabled immediately; only the visual feedback waits.
            .task(id: model.isBusy) {
                showingProgress = false
                guard model.isBusy else { return }
                do {
                    try await Task.sleep(for: .milliseconds(150))
                } catch { return }
                if !Task.isCancelled, model.isBusy {
                    showingProgress = true
                }
            }
    }
}

#if os(macOS)
    /// Keep these steps monotonic. Never unmount a scene for a later refresh.
    enum GalleryOpening {
        case waiting, grid, ready

        @MainActor func next(_ model: LibraryModel) -> Self {
            // An idle turn between initialize and the first refresh is
            // not the end of startup. Never flash an empty, still gated library.
            let waitingForGrant = model.appleAuthorization == .authorized && model.libraryInfo?.appleAccess != .full
            let terminal = model.settled && !model.isBusy && !waitingForGrant
            let interactive = model.view?.appleScanActive == true || model.libraryInfo?.appleAccess == .full
            let failed = model.errorMessage != nil || model.runtimeRecovery != .idle
            if self == .ready || terminal || interactive || failed {
                return .ready
            }
            return self == .grid || (model.gallery?.layout?.total ?? 0) > 0 ? .grid : .waiting
        }
    }
#endif

/// Keep a tab's stack and scroll position once visited, but do not mount a
/// second grid or the album list while opening the library.
struct GalleryTab<Content: View>: View {
    let selected: Bool
    @ViewBuilder let content: () -> Content
    @State private var visited = false

    var body: some View {
        if selected || visited {
            content().onAppear { visited = true }
        } else {
            Color.clear
        }
    }
}

extension OriginalMatchFilter {
    var title: String {
        switch self {
        case .matchingCopies: "複数の保存先で一致"
        case .noMatch: "照合済み・一致なし"
        case .needsReview: "照合未完了"
        }
    }
}
