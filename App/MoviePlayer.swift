import AVFoundation
import Combine
import Foundation
import Observation

/// The state of one player, as its controls show it.
@Observable @MainActor final class MoviePlayer {
    private(set) var isPlaying = false
    private(set) var time = 0.0
    private(set) var duration = 0.0
    var repeats: Bool
    var isMuted: Bool {
        didSet {
            player.isMuted = isMuted
            if isPlaying {
                sound.hold(holder, muted: isMuted) {}
            }
        }
    }

    @ObservationIgnored let player = AVPlayer()
    @ObservationIgnored private let holder = UUID()
    @ObservationIgnored private let sound: PlaybackSound
    @ObservationIgnored private var observations: Set<AnyCancellable> = []
    @ObservationIgnored private var clock: Any?
    @ObservationIgnored private var isScrubbing = false
    @ObservationIgnored private var resumes = false
    @ObservationIgnored private var isStarting = false

    init(
        _ item: AVPlayerItem, repeats: Bool = false, sound: PlaybackSound, failed: @escaping @MainActor () -> Void
    ) {
        self.repeats = repeats
        self.sound = sound
        isMuted = sound.othersArePlaying()
        player.isMuted = isMuted
        player.actionAtItemEnd = .none
        player.replaceCurrentItem(with: item)
        observe(item, failed: failed)
    }

    var isAtEnd: Bool {
        duration > 0 && time >= duration - 0.05
    }

    func play() {
        if isAtEnd {
            seek(to: 0)
        }
        isPlaying = true
        isStarting = true
        sound.hold(holder, muted: isMuted) { [weak self] in self?.start() }
    }

    func pause() {
        isPlaying = false
        isStarting = false
        player.pause()
        sound.release(holder)
    }

    func togglePlaying() {
        if isPlaying {
            pause()
        } else {
            play()
        }
    }

    func scrub(_ scrubs: Bool) {
        guard scrubs != isScrubbing else { return }
        isScrubbing = scrubs
        if scrubs {
            resumes = isPlaying
            isStarting = false
            player.pause()
        } else if resumes, !isAtEnd {
            play()
        } else {
            pause()
        }
    }

    func seek(to seconds: Double) {
        time = min(max(0, seconds), duration)
        player.seek(
            to: CMTime(seconds: time, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero
        )
    }

    func release() {
        observations.removeAll()
        if let clock {
            player.removeTimeObserver(clock)
        }
        clock = nil
        pause()
        player.currentItem?.cancelPendingSeeks()
        player.replaceCurrentItem(with: nil)
    }

    private func start() {
        guard isStarting else { return }
        isStarting = false
        player.play()
    }

    private func observe(_ item: AVPlayerItem, failed: @escaping @MainActor () -> Void) {
        item.publisher(for: \.status).receive(on: DispatchQueue.main).sink { status in
            if status == .failed {
                failed()
            }
        }.store(in: &observations)
        item.publisher(for: \.duration).receive(on: DispatchQueue.main).sink { [weak self] duration in
            if duration.isNumeric {
                self?.duration = duration.seconds
            }
        }.store(in: &observations)
        // Another app can take the sound, and headphones can be unplugged.
        player.publisher(for: \.timeControlStatus).receive(on: DispatchQueue.main).sink { [weak self] _ in
            self?.notePause()
        }.store(in: &observations)
        NotificationCenter.default.publisher(for: AVPlayerItem.didPlayToEndTimeNotification, object: item)
            .receive(on: DispatchQueue.main).sink { [weak self] _ in self?.end() }.store(in: &observations)
        clock = player.addPeriodicTimeObserver(
            forInterval: CMTime(value: 1, timescale: 10), queue: .main
        ) { [weak self] time in
            MainActor.assumeIsolated { self?.reach(time) }
        }
    }

    private func reach(_ time: CMTime) {
        if !isScrubbing, time.isNumeric {
            self.time = time.seconds
        }
    }

    private func notePause() {
        if isPlaying, !isStarting, !isScrubbing, player.timeControlStatus == .paused {
            pause()
        }
    }

    private func end() {
        guard isPlaying, !isScrubbing else { return }
        if repeats {
            seek(to: 0)
        } else {
            time = duration
            pause()
        }
    }
}
