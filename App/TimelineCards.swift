import SuwopShell
import SwiftUI

struct TimelineCards: View {
    private struct Year: Identifiable {
        let id: Int
        let title: String
        var bands: [PhotoWindow.Band]
    }

    let model: LibraryModel
    let window: PhotoWindow
    let navigation: GalleryNavigation
    let open: (Cursor) -> Void

    var body: some View {
        ScrollViewReader { reader in
            ScrollView {
                if window.grouping == .years {
                    ReadableGrid(narrowest: 160, spacing: 12, rowSpacing: 20) {
                        ForEach(window.bands) { card($0) }
                    }.scrollTargetLayout().padding(16)
                } else {
                    months.padding(16)
                }
            }
            .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.5) { visible in
                let first = window.bands.first { visible.contains($0.id) }
                let isTop = first?.id == window.bands.first?.id
                navigation.passed(isTop ? nil : first?.section.start, showsDay: false)
            }
            .overlay {
                if let failure = window.failure {
                    Text(failure)
                } else if window.layout?.total == 0 {
                    GalleryEmptyResults(model: model, window: window)
                }
            }
            .task(id: PhotoArrival(navigation, window: window)) { await arrive(reader) }
        }
    }

    private var months: some View {
        LazyVStack(alignment: .leading, spacing: 28) {
            ForEach(years) { year in
                VStack(alignment: .leading, spacing: 12) {
                    Text(year.title).font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    ReadableGrid(narrowest: 104, spacing: 12, rowSpacing: 16) {
                        ForEach(year.bands) { card($0) }
                    }.scrollTargetLayout()
                }
            }
        }
    }

    private func card(_ band: PhotoWindow.Band) -> some View {
        Button { open(band.section.start) } label: {
            SectionCover(model: model, window: window, section: band.section, title: title(band.section))
        }
        .buttonStyle(.plain)
        .id(band.id)
    }

    private func arrive(_ reader: ScrollViewProxy) async {
        guard let destination = navigation.destination(for: window), window.layout != nil else { return }
        let row = await window.row(for: destination.cursor)
        guard !Task.isCancelled, navigation.destination == destination, row != nil || !window.isOutdated
        else { return }
        if let row, let band = window.band(at: row) {
            reader.scrollTo(band.id, anchor: .center)
        }
        navigation.arrived()
    }

    private var years: [Year] {
        window.bands.reduce(into: []) { years, band in
            let date = band.section.start.instant.map(Date.init(timeIntervalSince1970:))
            let id = date?.gregorianYear ?? 0
            if years.last?.id == id {
                years[years.count - 1].bands.append(band)
            } else {
                years.append(Year(
                    id: id,
                    title: date?.formatted(.dateTime.year()) ?? window.spec.sort.unknownDate,
                    bands: [band]
                ))
            }
        }
    }

    private func title(_ section: DateSection) -> String {
        guard let instant = section.start.instant else { return window.spec.sort.unknownDate }
        let date = Date(timeIntervalSince1970: instant)
        return window.grouping == .years ? date.formatted(.dateTime.year()) : date.formatted(.dateTime.month(.wide))
    }
}

private struct SectionCover: View {
    private struct Contents: Equatable {
        let photo: Int64
        let seq: Int64?
    }

    let model: LibraryModel
    let window: PhotoWindow
    let section: DateSection
    let title: String
    @State private var tile: PhotoTile?

    var body: some View {
        CoverCard(model: model, cover: tile?.preview, title: title, detail: "\(section.count.formatted()) 枚")
            .task(id: Contents(photo: section.start.id, seq: window.layout?.seq)) {
                let found = try? await model.query?.tiles(.init(ids: [section.start.id])).tiles.first
                if !Task.isCancelled {
                    tile = found
                }
            }
    }
}
