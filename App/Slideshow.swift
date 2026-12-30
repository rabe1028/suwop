import Foundation
import Observation
import SuwopShell

@Observable @MainActor final class Slideshow {
    struct Slide {
        let number: Int
        let tile: PhotoTile
        let identifier: String
        let image: PlatformImage
    }

    private static let patience = 5

    private(set) var slide: Slide?
    private(set) var failure: String?
    private(set) var goesForward = true
    private(set) var isPlaying = true
    private(set) var isOver = false
    var repeats = false
    @ObservationIgnored private let model: LibraryModel
    @ObservationIgnored private let photos: SlideshowPhotos
    @ObservationIgnored private let opening: PhotoTile?
    @ObservationIgnored private var moving: Task<Void, Never>?

    init(_ photos: SlideshowPhotos, at tile: PhotoTile?, model: LibraryModel) {
        self.photos = photos
        self.model = model
        opening = tile
    }

    /// A photo leaves the screen as soon as the access to it changes.
    var visible: Slide? {
        slide.flatMap { $0.identifier == model.tileID($0.tile.preview) && !isReadOnly($0.tile) ? $0 : nil }
    }

    func begin() {
        if slide == nil {
            move { query in try await self.photos.start(at: self.opening, query) }
        }
    }

    func move(by step: Int) {
        guard let place = slide?.tile else { return begin() }
        goesForward = step > 0
        move(step) { query in try await self.photos.photo(step, from: place, query) }
    }

    func togglePlaying() {
        isPlaying.toggle()
        if isPlaying, isOver {
            goesForward = true
            move { query in try await self.photos.first(query) }
        }
    }

    func retry() {
        failure = nil
        isPlaying = true
        move { [slide, opening] query in try await self.photos.start(at: slide?.tile ?? opening, query) }
    }

    func stop() {
        isPlaying = false
        moving?.cancel()
        model.preparePreviews([])
    }

    /// The photo can be deleted, hidden or edited while it is on screen.
    func recheck() async {
        guard let slide, let query = model.query,
              let found = try? await query.tiles(.init(ids: [slide.tile.id])).tiles,
              !Task.isCancelled, self.slide?.number == slide.number else { return }
        guard var current = found.first else {
            self.slide = nil
            return move { query in try await self.photos.photo(1, from: slide.tile, query) }
        }
        if visible == nil || model.tileID(current.preview) != slide.identifier {
            current.cursor = slide.tile.cursor
            move { [current] _ in current }
        }
    }

    private func move(_ step: Int = 1, to find: @escaping @MainActor (LibraryQuery) async throws -> PhotoTile?) {
        moving?.cancel()
        isOver = false
        moving = Task {
            do {
                guard let query = model.query else { throw CancellationError() }
                try await show(find(query), step: step, query)
                try? await prepareNext(query)
            } catch {
                if !Task.isCancelled {
                    failure = (error is CancellationError ? PreviewLoadError.accessChanged : error).userFacingMessage
                    isPlaying = false
                }
            }
        }
    }

    private func show(_ first: PhotoTile?, step: Int, _ query: LibraryQuery) async throws {
        var next = first
        var startedOver = false
        var failures = 0
        var lastFailure: Error?
        while true {
            if next == nil, step > 0, repeats, !startedOver {
                startedOver = true
                next = try await photos.first(query)
            }
            try Task.checkCancellation()
            guard let tile = next else {
                if slide == nil, let lastFailure {
                    throw lastFailure
                }
                return finish(step)
            }
            if !isReadOnly(tile) {
                do {
                    return try await show(tile)
                } catch {
                    try Task.checkCancellation()
                    failures += 1
                    lastFailure = error
                    if failures == Self.patience {
                        throw error
                    }
                }
            }
            next = try await photos.photo(step, from: tile, query)
        }
    }

    private func show(_ tile: PhotoTile) async throws {
        let identifier = model.tileID(tile.preview)
        let image = try await model.preview(tile.preview)
        try Task.checkCancellation()
        failure = nil
        slide = Slide(number: (slide?.number ?? 0) + 1, tile: tile, identifier: identifier, image: image)
    }

    private func finish(_ step: Int) {
        if step > 0 {
            isOver = true
            isPlaying = false
        }
    }

    private func prepareNext(_ query: LibraryQuery) async throws {
        guard let slide, isPlaying else { return }
        var next = try await photos.photo(1, from: slide.tile, query)
        if next == nil, repeats {
            next = try await photos.first(query)
        }
        try Task.checkCancellation()
        model.preparePreviews([next?.preview].compactMap(\.self))
    }

    private func isReadOnly(_ tile: PhotoTile) -> Bool {
        model.isReadOnly(tile.preview.key)
    }
}
