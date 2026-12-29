import SuwopShell
import SwiftUI

struct LibraryBrowse: Equatable {
    var filter = PhotoFilter.all
    var destination: GalleryDestinationKey?
    var originalMatch: OriginalMatchFilter?
    var sort = PhotoSort.newest
    var grouping = Grouping.all

    var isFiltered: Bool {
        filter != .all || destination != nil || originalMatch != nil
    }

    var unfiltered: Self {
        Self(sort: sort, grouping: grouping)
    }

    func showsSamePhotos(as other: Self) -> Bool {
        filter == other.filter && destination == other.destination && originalMatch == other.originalMatch
    }

    var options: BrowserOptions {
        BrowserOptions(
            destination: destination,
            filter: filter,
            originalMatch: originalMatch,
            query: "",
            sort: sort,
            timeZone: TimeZone.current.identifier
        )
    }
}

struct LibraryBar: View {
    let model: LibraryModel
    let selecting: Bool

    var body: some View {
        VStack(spacing: 8) {
            LibraryActivity(model: model)
            if selecting {
                GallerySelectionBar(model: model)
            }
        }
    }
}

struct LibraryActivity: View {
    @ObservedObject var model: LibraryModel
    @State private var showsProgress = false

    var body: some View {
        ZStack {
            if showsProgress, model.isBusy {
                HStack(spacing: 12) {
                    ProgressView().controlSize(.small)
                    LibraryProgressText(progress: model.progress, fallback: model.view?.status ?? "")
                        .font(.caption).lineLimit(2)
                    Button("停止") { model.stop() }.font(.caption.bold())
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
                .glassEffect()
            }
        }
        // Busy actions are disabled immediately. Fast writes finish before the feedback would appear.
        .task(id: model.isBusy) {
            showsProgress = false
            guard model.isBusy else { return }
            try? await Task.sleep(for: .milliseconds(150))
            if !Task.isCancelled, model.isBusy {
                showsProgress = true
            }
        }
    }
}
