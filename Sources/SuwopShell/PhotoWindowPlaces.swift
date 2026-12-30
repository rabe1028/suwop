import Foundation

public extension PhotoWindow {
    func tile(at index: Int) -> PhotoTile? {
        guard grouping == .all, index >= 0 else { return nil }
        return tile(row: index / width + 1, column: index % width)
    }

    func show(around index: Int) {
        let row = index / width + 1
        show(Array(max(1, row - 1) ... row + 1))
    }
}

public extension PhotoWindow {
    /// Every month of these photos in their order. Nil when the photos changed while it was read.
    func months() async throws -> [DateSection]? {
        guard let seq = layout?.seq, spec.sort != .name,
              let page = try await everySection(by: .months), page.seq == seq else { return nil }
        return page.sections
    }

    func tiles(in band: Band) async throws -> [PhotoTile]? {
        guard let seq = layout?.seq else { return nil }
        var tiles: [PhotoTile] = []
        var anchor = band.section.start
        while tiles.count < Int(band.section.count) {
            let page = try await query.page(.init(
                anchor: anchor,
                grouping: grouping,
                limit: 256,
                section: band.section.key,
                skip: tiles.isEmpty ? 0 : 1,
                spec: spec
            ))
            guard page.seq == seq, let last = page.tiles.last else { return nil }
            tiles += page.tiles
            anchor = last.cursor
        }
        return tiles
    }
}

extension PhotoWindow {
    /// There are few months and years, and all of them keep their place on screen when the catalog changes.
    func openingSections() async throws -> SectionPage? {
        let page = DateSections(grouping: grouping, limit: 16, spec: spec)
        return switch grouping {
        case .all: try await query.openingSections(page)
        case .days: try await query.sections(page)
        case .months, .years: try await everySection(by: grouping)
        }
    }

    func everySection(by grouping: Grouping) async throws -> SectionPage? {
        var page = try await query.sections(.init(grouping: grouping, limit: 256, spec: spec))
        let seq = page.seq
        var sections = page.sections
        while let after = page.next {
            page = try await query.sections(.init(after: after, grouping: grouping, limit: 256, spec: spec))
            guard page.seq == seq else { return nil }
            sections += page.sections
        }
        return SectionPage(sections: sections, seq: seq)
    }
}

public extension PhotoWindow {
    /// Stands in while the library cannot be read yet, so the grid is one view before and after.
    static func unread() -> PhotoWindow {
        PhotoWindow(query: NothingToRead(), request: GalleryLayout(
            grouping: .all,
            spec: BrowserOptions(filter: .all, query: "", sort: .newest, timeZone: TimeZone.current.identifier)
        ))
    }
}

private struct NothingToRead: WindowReading {
    func sectionHint(_: PositionOf) async throws -> SectionHint {
        throw CancellationError()
    }

    func position(_: PositionOf) async throws -> PhotoPosition {
        throw CancellationError()
    }

    func layout(_: GalleryLayout) async throws -> WindowLayout {
        throw CancellationError()
    }

    func sections(_: DateSections) async throws -> SectionPage {
        throw CancellationError()
    }

    func page(_: GalleryPage) async throws -> TilePage {
        throw CancellationError()
    }

    func delta(_: WindowDelta) async throws -> WindowDeltaReply {
        throw CancellationError()
    }
}
