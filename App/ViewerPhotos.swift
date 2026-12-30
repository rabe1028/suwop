import Foundation
import Observation
import SuwopShell

@Observable @MainActor final class ViewerPhotos {
    struct Place: Equatable {
        let layout: Int64?
        let isKnown: Bool
        let arriving: String?
    }

    struct Subject: Equatable {
        let photo: Int64?
        let catalog: Int64
        let access: UUID
        let checks: Int
    }

    struct Neighbours: Equatable {
        let index: Int?
        let previous: PreviewRef?
        let next: PreviewRef?

        static func == (one: Self, other: Self) -> Bool {
            one.index == other.index && one.previous?.cacheId == other.previous?.cacheId
                && one.next?.cacheId == other.next?.cacheId
        }
    }

    private struct Departed {
        let tile: PhotoTile
        let place: Int
    }

    let source: ViewerRequest.Source
    private(set) var shown: PhotoTile?
    private(set) var index: Int?
    /// The layout that the index counts in. Photos can arrive before the place in a new one is known.
    private var placed: Int64?
    /// A photo that left the order while it was on screen, such as one that is no longer a favorite.
    /// It keeps its place, so that the same button can bring it back.
    private var departed: Departed?
    private(set) var record: AssetReply?
    private(set) var missing = false
    private var cursor: PhotoViewerCursor
    private var window: PhotoWindow?
    private var listed: [PhotoTile]

    init(_ request: ViewerRequest) {
        source = request.source
        cursor = PhotoViewerCursor(anchor: request.key)
        listed = request.source.list ?? []
        shown = request.tile
        index = listed.firstIndex { $0.id == request.tile?.id }
    }

    var total: Int? {
        guard source.list == nil else { return listed.count }
        return window?.layout.map { Int($0.total) + (departed == nil ? 0 : 1) }
    }

    func tile(at index: Int) -> PhotoTile? {
        guard source.list == nil else { return listed.indices.contains(index) ? listed[index] : nil }
        return index == departed?.place ? departed?.tile : window?.tile(at: placeInWindow(index))
    }

    private func placeInWindow(_ index: Int) -> Int {
        departed.map { index > $0.place ? index - 1 : index } ?? index
    }

    private var isPlaced: Bool {
        source.list != nil || placed == window?.layout?.seq
    }

    func neighbour(_ step: Int, of index: Int) -> PhotoTile? {
        isPlaced ? tile(at: index + step) : nil
    }

    var neighbours: Neighbours {
        Neighbours(
            index: index,
            previous: index.flatMap { neighbour(-1, of: $0)?.preview },
            next: index.flatMap { neighbour(1, of: $0)?.preview }
        )
    }

    var place: Place {
        Place(layout: window?.layout?.seq, isKnown: isPlaced, arriving: arriving?.preview.cacheId)
    }

    func subject(in model: LibraryModel) -> Subject {
        Subject(
            photo: shown?.id,
            catalog: model.catalogSeq,
            access: model.thumbnailGeneration,
            checks: model.details.checks
        )
    }

    func photo(in model: LibraryModel) -> UnifiedPhoto? {
        guard let detail = model.details[self], detail.id == shown?.id else { return nil }
        return detail.photo
    }

    /// The place in an order by date added carries that date, so the day of the photo waits for its details.
    func captureDate(in model: LibraryModel) -> Date? {
        if let source = photo(in: model).flatMap(model.displayedSource) {
            return source.capturedAt
        }
        guard !source.specification(library: model.view?.browser).sort.ordersByAddition else { return nil }
        return shown?.cursor.instant.map(Date.init(timeIntervalSince1970:))
    }

    func open(_ model: LibraryModel) async {
        guard let query = model.query, source.list == nil, !source.isReview else { return }
        let spec = source.specification(library: model.view?.browser)
        let next = model.makeWindow(.init(grouping: .all, spec: spec), reader: query)
        await next.reload()
        if !Task.isCancelled {
            window = next
            if let failure = next.failure {
                model.errorMessage = failure
            }
        }
    }

    func show(_ next: Int) {
        guard let total, (0 ..< total).contains(next) else { return }
        index = next
        placed = window?.layout?.seq
        window?.show(around: placeInWindow(next))
        if let tile = tile(at: next) {
            cursor = PhotoViewerCursor(anchor: tile.preview.key)
            display(tile)
        }
    }

    func turn(by step: Int) {
        if isPlaced, let index {
            show(index + step)
        }
    }

    /// A swipe can end after the order changed. The photo it ended on stays, and its place is read again.
    func turned(to tile: PhotoTile, at index: Int) {
        let index = listed.firstIndex { $0.id == tile.id } ?? index
        if self.tile(at: index)?.id == tile.id {
            return show(index)
        }
        self.index = index
        placed = nil
        cursor = PhotoViewerCursor(anchor: tile.preview.key)
        display(tile)
    }

    /// Shows a photo that was not reached by turning. A list that lacks it takes it in after the one on screen.
    func visit(_ tile: PhotoTile) {
        if source.list != nil, !listed.contains(where: { $0.id == tile.id }) {
            listed.insert(tile, at: index.map { $0 + 1 } ?? 0)
        }
        turned(to: tile, at: index ?? 0)
    }

    func point(to key: AssetKey, in photo: UnifiedPhoto) {
        cursor.point(to: key, in: photo)
    }

    private func display(_ tile: PhotoTile) {
        if shown?.id != tile.id {
            record = nil
        }
        shown = tile
        missing = false
    }
}

extension ViewerPhotos {
    /// The order changes, the place in it is found and its photo arrives, often all in one frame.
    /// SwiftUI drops the third change of a value in a frame, which would leave a removed photo on screen.
    func follow(_ model: LibraryModel) async {
        await locate(in: model)
        var reached: Place?
        for await place in Observations({ self.place }) where place != reached {
            reached = place
            if place.isKnown {
                arrive()
            } else {
                await locate(in: model)
            }
        }
    }

    func locate(in model: LibraryModel) async {
        guard let query = model.query else { return }
        do {
            if source.isReview {
                try await locateReviewed(query)
            } else if source.list != nil {
                try await locateListed(query)
            } else {
                try await locateInWindow(query)
            }
        } catch {
            if !Task.isCancelled {
                model.errorMessage = error.userFacingMessage
            }
        }
    }

    private func locateReviewed(_ query: LibraryQuery) async throws {
        let everything = source.specification(library: nil)
        let reply = try await query.viewerAnchor(.init(grouping: .all, key: cursor.anchor, spec: everything))
        guard let id = reply.cursor?.id, let tile = try await current(id, query) else {
            return clear()
        }
        display(tile)
    }

    /// Content search has its own order, so neighbours come from its results instead of the catalog.
    private func locateListed(_ query: LibraryQuery) async throws {
        let current = try await query.tiles(.init(ids: listed.map(\.id))).tiles
        try Task.checkCancellation()
        let before = index ?? 0
        listed = current
        let next = current.firstIndex { $0.id == shown?.id || $0.preview.key == cursor.anchor }
            ?? min(before, current.count - 1)
        guard current.indices.contains(next) else { return clear() }
        show(next)
    }

    private func locateInWindow(_ query: LibraryQuery) async throws {
        guard let window, let layout = window.layout else { return }
        if isPlaced, index != nil {
            return arrive()
        }
        let before = index.map(placeInWindow)
        if let before, let tile = window.tile(at: before), tile.id == shown?.id {
            settle(at: before, in: window, layout)
            return display(tile)
        }
        let reply = try await anchor(query, spec: window.spec)
        try Task.checkCancellation()
        // Another layout is on its way when these differ, and this runs again for it.
        guard reply.seq == window.layout?.seq else { return }
        if let found = reply.position {
            return settle(at: Int(found.index), in: window, layout)
        }
        let remaining: PhotoTile? = if let id = shown?.id {
            try await current(id, query)
        } else {
            nil
        }
        try Task.checkCancellation()
        guard reply.seq == window.layout?.seq else { return }
        if let remaining {
            stay(remaining, at: before, layout)
        } else if let before, layout.total > 0 {
            settle(at: min(before, Int(layout.total) - 1), in: window, layout)
        } else {
            clear()
        }
    }

    private func settle(at place: Int, in window: PhotoWindow, _ layout: WindowLayout) {
        departed = nil
        index = place
        placed = layout.seq
        window.show(around: place)
    }

    private func stay(_ tile: PhotoTile, at before: Int?, _ layout: WindowLayout) {
        if let before {
            let place = min(before, Int(layout.total))
            departed = Departed(tile: tile, place: place)
            index = place
            placed = layout.seq
        }
        display(tile)
    }

    /// The photo can outlive the copy that was on screen.
    private func anchor(_ query: LibraryQuery, spec: BrowserOptions) async throws -> AnchorReply {
        let reply = try await query.viewerAnchor(.init(grouping: .all, key: cursor.anchor, spec: spec))
        guard reply.cursor == nil, let id = shown?.id, let survivor = try await current(id, query),
              survivor.preview.key != cursor.anchor else { return reply }
        cursor = PhotoViewerCursor(anchor: survivor.preview.key)
        return try await query.viewerAnchor(.init(grouping: .all, key: cursor.anchor, spec: spec))
    }

    private func current(_ id: Int64, _ query: LibraryQuery) async throws -> PhotoTile? {
        try await query.tiles(.init(ids: [id])).tiles.first
    }

    private func clear() {
        shown = nil
        index = nil
        departed = nil
        record = nil
        missing = true
    }

    var arriving: PhotoTile? {
        index.flatMap { neighbour(0, of: $0) }
    }

    func arrive() {
        if let index, let arriving {
            if arriving.id == shown?.id {
                display(arriving)
            } else {
                show(index)
            }
        }
    }

    func describe(in model: LibraryModel) async {
        guard let query = model.query, let shown else {
            model.details[self] = nil
            return
        }
        do {
            guard try await current(shown.id, query) != nil else {
                try Task.checkCancellation()
                model.details[self] = nil
                return
            }
            let detail = try await query.photoDetail(.init(id: shown.id))
            var record: AssetReply?
            if let choice = detail.previewChoices.first(where: \.selected) {
                record = try await query.assetRecord(.init(key: choice.key))
            }
            try Task.checkCancellation()
            model.details[self] = detail
            self.record = record
            cursor.remember(detail.photo)
        } catch {
            if !Task.isCancelled {
                model.details[self] = nil
                model.errorMessage = error.userFacingMessage
            }
        }
    }
}
