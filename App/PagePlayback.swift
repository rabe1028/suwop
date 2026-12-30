import AVFoundation
import Foundation
import Observation
import SuwopShell

/// One version of one copy. Any change to the photo or to the access to it makes another one.
struct PageMedia: Equatable {
    let photo: Int64
    let key: AssetKey
    let identifier: String
    let kind: PlaybackKind
}

struct PageMovie {
    let item: AVPlayerItem
    let isPermitted: @MainActor () -> Bool
    let isCurrent: @MainActor () async -> Bool
    var discard: @MainActor () -> Void = {}
}

/// Plays the photo on screen inside of its page, and nothing else.
@Observable @MainActor final class PagePlayback {
    enum Phase: Equatable {
        case idle, ready
        case loading(Double?)
        case failed(String)
    }

    typealias Progress = @MainActor (Double) -> Void
    typealias Load = @MainActor (PageMedia, @escaping Progress) async throws -> PageMovie

    private(set) var phase = Phase.idle
    private(set) var media: PageMedia?
    private var player: MoviePlayer?
    @ObservationIgnored private var movie: PageMovie?
    @ObservationIgnored private var loading: Task<Void, Never>?
    @ObservationIgnored private let load: Load
    @ObservationIgnored private let sound: PlaybackSound

    init(sound: PlaybackSound = .shared, load: @escaping Load) {
        self.sound = sound
        self.load = load
    }

    func follow(_ media: PageMedia?) {
        if media != self.media {
            stop()
            self.media = media
        }
    }

    /// The page that is left stays in sight until the next one has settled.
    func player(on photo: Int64) -> MoviePlayer? {
        media?.photo == photo ? player : nil
    }

    func play() {
        guard let media else { return }
        if let player {
            return player.play()
        }
        guard loading == nil else { return }
        phase = .loading(nil)
        let progress: Progress = { [weak self] fraction in
            if case .loading = self?.phase, self?.media == media {
                self?.phase = .loading(fraction)
            }
        }
        loading = Task {
            do {
                let movie = try await load(media, progress)
                guard !Task.isCancelled else { return movie.discard() }
                start(movie)
            } catch {
                if !Task.isCancelled {
                    fail(error is CancellationError ? PreviewLoadError.accessChanged : error)
                }
            }
        }
    }

    /// A movie that is still being read would start by itself once it arrives.
    func pause() {
        if loading != nil {
            stop()
        }
        player?.pause()
    }

    func stop() {
        loading?.cancel()
        loading = nil
        player?.release()
        player = nil
        movie?.discard()
        movie = nil
        phase = .idle
    }

    /// Native changes arrive before the catalog hears of them.
    func withdraw() {
        if movie?.isPermitted() == false {
            stop()
        }
    }

    func recheck() async {
        guard let movie, let player else { return }
        let isCurrent = await movie.isCurrent()
        if !isCurrent, self.player === player {
            stop()
        }
    }

    private func start(_ movie: PageMovie) {
        loading = nil
        guard movie.isPermitted() else {
            movie.discard()
            return fail(PreviewLoadError.accessChanged)
        }
        self.movie = movie
        let player = MoviePlayer(movie.item, sound: sound) { [weak self] in
            self?.stop()
            self?.fail(SuwopError("動画を再生できません。"))
        }
        self.player = player
        phase = .ready
        player.play()
    }

    private func fail(_ error: Error) {
        loading = nil
        phase = .failed(error.userFacingMessage)
    }
}
