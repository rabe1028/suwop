import Foundation
import SuwopShell

/// Read one at a time from the photo on screen, so the length of a slideshow takes no memory.
enum SlideshowPhotos {
    case matching(BrowserOptions)
    case chosen([Int64])

    @MainActor func start(at tile: PhotoTile?, _ query: LibraryQuery) async throws -> PhotoTile? {
        guard var tile else { return try await first(query) }
        if case let .matching(spec) = self {
            let anchor = ViewerAnchor(grouping: .all, key: tile.preview.key, spec: spec)
            tile.cursor = try await query.viewerAnchor(anchor).cursor ?? tile.cursor
        }
        return tile
    }

    @MainActor func first(_ query: LibraryQuery) async throws -> PhotoTile? {
        switch self {
        case let .matching(spec):
            guard let cursor = try await query.firstCursor(in: spec) else { return nil }
            return try await query.viewerPage(.init(after: 1, before: 0, cursor: cursor, spec: spec)).items.first
        case let .chosen(ids):
            return try await query.firstRemaining(of: ids)
        }
    }

    @MainActor func photo(_ step: Int, from tile: PhotoTile, _ query: LibraryQuery) async throws -> PhotoTile? {
        switch self {
        case let .matching(spec):
            let request = ViewerPage(after: step > 0 ? 1 : 0, before: step > 0 ? 0 : 1, cursor: tile.cursor, spec: spec)
            return try await query.viewerPage(request).items.first { !$0.cursor.isAtSamePlace(as: tile.cursor) }
        case let .chosen(ids):
            guard let place = ids.firstIndex(of: tile.id) else { return nil }
            return try await query.firstRemaining(
                of: step > 0 ? Array(ids[(place + 1)...]) : ids[..<place].reversed()
            )
        }
    }
}

extension SlideshowPhotos {
    /// Nil for a single copy under review, which has no photos beside it.
    init?(_ source: ViewerRequest.Source, library: BrowserOptions?) {
        switch source {
        case .library, .matching: self = .matching(source.specification(library: library))
        case let .listed(tiles): self = .chosen(tiles.map(\.id))
        case .review: return nil
        }
    }
}

extension LibraryModel {
    func slideshow(ofEvery spec: BrowserOptions) async -> ViewerRequest? {
        await slideshow { _ in .matching(spec) }
    }

    /// The selected photos, or every photo of the list when none are selected.
    func slideshow(ofSelected spec: BrowserOptions) async -> ViewerRequest? {
        let count = Int(selection.photos)
        guard count > 0 else { return await slideshow(ofEvery: spec) }
        return await slideshow { query in
            let ids = try await query.photos(in: spec, atMost: count, where: \.selected)
            guard ids.count < count else { return .chosen(ids) }
            // A search selects photos with similar content too, which are not among its matches.
            let everything = BrowserOptions(filter: .all, query: "", sort: .newest)
            return try await .chosen(query.photos(in: everything, atMost: count, where: \.selected))
        }
    }

    /// The photos on screen, or the chosen ones even when a later condition leaves them out.
    func slideshow(
        of album: AlbumKey, _ browse: AlbumBrowse = AlbumBrowse(), choosing keys: Set<AssetKey>
    ) async -> ViewerRequest? {
        guard !keys.isEmpty else { return await slideshow(ofEvery: browse.options(in: album)) }
        let everything = AlbumBrowse(order: browse.order).options(in: album)
        return await slideshow { query in
            try await .chosen(query.photos(in: everything, atMost: keys.count) {
                keys.contains($0.candidate ?? $0.preview.key)
            })
        }
    }

    private func slideshow(_ choose: (LibraryQuery) async throws -> SlideshowPhotos) async -> ViewerRequest? {
        guard let query else { return nil }
        do {
            let photos = try await choose(query)
            if let first = try await photos.first(query) {
                return ViewerRequest(key: first.preview.key, tile: first, slideshow: photos)
            }
            errorMessage = "スライドショーにできる写真がありません。"
        } catch {
            if !Task.isCancelled {
                errorMessage = error.userFacingMessage
            }
        }
        return nil
    }
}

extension LibraryQuery {
    /// Goes through the list page by page and keeps only the identifiers of the chosen photos.
    @MainActor func photos(
        in spec: BrowserOptions, atMost count: Int, where isChosen: (PhotoTile) -> Bool
    ) async throws -> [Int64] {
        guard var anchor = try await firstCursor(in: spec) else { return [] }
        var chosen: [Int64] = []
        var reached: Cursor?
        while chosen.count < count {
            try Task.checkCancellation()
            let page = try await page(.init(anchor: anchor, grouping: .all, limit: 256, skip: 0, spec: spec)).tiles
            let unread = page.drop { tile in reached.map(tile.cursor.isAtSamePlace) ?? false }
            guard let last = unread.last?.cursor else { break }
            chosen += unread.filter(isChosen).map(\.id)
            anchor = last
            reached = last
        }
        return Array(chosen.prefix(count))
    }

    fileprivate func firstCursor(in spec: BrowserOptions) async throws -> Cursor? {
        try await sections(.init(grouping: .all, limit: 1, spec: spec)).sections.first?.start
    }

    fileprivate func firstRemaining(of ids: [Int64]) async throws -> PhotoTile? {
        for start in stride(from: 0, to: ids.count, by: 64) {
            try Task.checkCancellation()
            if let tile = try await tiles(.init(ids: Array(ids[start...].prefix(64)))).tiles.first {
                return tile
            }
        }
        return nil
    }
}

private extension Cursor {
    func isAtSamePlace(as other: Cursor) -> Bool {
        id == other.id && ordinal == other.ordinal
    }
}
