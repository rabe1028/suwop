import AVFoundation
import Foundation
import Observation
import Photos
import SuwopShell

/// One version of one copy. Any change to the photo or to the access to it makes another one.
struct PageMedia: Equatable {
    let photo: Int64
    let key: AssetKey
    let members: [AssetKey]
    let identifier: String
    let kind: PlaybackKind
}

enum PageContent {
    case movie(AVPlayerItem, repeats: Bool)
    case live(PHLivePhoto)
}

struct PageMovie {
    let content: PageContent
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
    typealias Describe = @MainActor (PageMedia) async -> PageMotion?

    private(set) var phase = Phase.idle
    private(set) var media: PageMedia?
    private(set) var motion: PageMotion?
    private var player: MoviePlayer?
    private var live: LivePlayer?
    @ObservationIgnored private var movie: PageMovie?
    @ObservationIgnored private var loading: Task<Void, Never>?
    @ObservationIgnored private var describing: Task<Void, Never>?
    @ObservationIgnored private var isPressed = false
    @ObservationIgnored private var session = 0
    @ObservationIgnored private let describe: Describe
    @ObservationIgnored private let load: Load
    @ObservationIgnored private let sound: PlaybackSound

    init(sound: PlaybackSound = .shared, describe: @escaping Describe, load: @escaping Load) {
        self.sound = sound
        self.describe = describe
        self.load = load
    }

    func follow(_ media: PageMedia?) {
        guard media != self.media else { return }
        stop()
        describing?.cancel()
        self.media = media
        motion = nil
        guard let media else { return }
        describing = Task {
            let found = await describe(media)
            if !Task.isCancelled {
                motion = found
            }
        }
    }

    /// The page that is left stays in sight until the next one has settled.
    func player(on photo: Int64) -> MoviePlayer? {
        media?.photo == photo ? player : nil
    }

    func live(on photo: Int64) -> LivePlayer? {
        media?.photo == photo ? live : nil
    }

    /// Originals on a server come through the work queue of the library, which shows its own progress.
    var readsOriginals: Bool {
        if case .loading = phase {
            return media?.key.provider == .immich
        }
        return false
    }

    func play() {
        guard let media else { return }
        if let player {
            return player.play()
        }
        isPressed = true
        if let live {
            return live.play()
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

    /// A Live Photo moves for as long as it is held. One that arrives after the release stays still.
    func press(_ presses: Bool) {
        guard motion == .live else { return }
        if presses {
            play()
        } else {
            isPressed = false
            live?.stop()
        }
    }

    /// A movie that is still being read would start by itself once it arrives.
    func pause() {
        if loading != nil {
            stop()
        }
        player?.pause()
        live?.stop()
    }

    func stop() {
        session += 1
        loading?.cancel()
        loading = nil
        player?.release()
        player = nil
        live?.stop()
        live = nil
        isPressed = false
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
        guard let movie else { return }
        let session = session
        let isCurrent = await movie.isCurrent()
        if !isCurrent, session == self.session {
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
        phase = .ready
        switch movie.content {
        case let .movie(item, repeats):
            let player = MoviePlayer(item, repeats: repeats, sound: sound) { [weak self] in
                self?.stop()
                self?.fail(SuwopError("動画を再生できません。"))
            }
            self.player = player
            player.play()
        case let .live(photo):
            let live = LivePlayer(photo, sound: sound)
            self.live = live
            if isPressed {
                live.play()
            }
        }
    }

    private func fail(_ error: Error) {
        loading = nil
        phase = .failed(error.userFacingMessage)
    }
}
