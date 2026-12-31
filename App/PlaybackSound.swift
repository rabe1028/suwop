import AVFoundation
import Foundation

/// The audio session belongs to the whole app. It is changed for the first playback and restored after the last one.
@MainActor final class PlaybackSound {
    enum Use: Int {
        case none, silent, audible
    }

    typealias Apply = @MainActor (Use, _ mixes: @escaping @MainActor () -> Void) -> Void

    static let shared = PlaybackSound(othersArePlaying: systemIsPlaying, apply: systemSession())
    let othersArePlaying: @MainActor () -> Bool
    private let apply: Apply
    private var holders: [UUID: Use] = [:]
    private var use = Use.none
    private var changes = 0
    private var isSettled = true
    private var waiting: [@MainActor () -> Void] = []

    init(othersArePlaying: @escaping @MainActor () -> Bool, apply: @escaping Apply) {
        self.othersArePlaying = othersArePlaying
        self.apply = apply
    }

    /// Playback starts in `ready`. One that starts earlier would silence other apps, even without a sound of its own.
    func hold(_ holder: UUID, muted: Bool, ready: @escaping @MainActor () -> Void) {
        holders[holder] = muted ? .silent : .audible
        waiting.append(ready)
        update()
    }

    func release(_ holder: UUID) {
        holders[holder] = nil
        update()
    }

    private func update() {
        let wanted = holders.values.max { $0.rawValue < $1.rawValue } ?? .none
        // A session that ends while a muted movie goes on would stop the movie.
        if wanted == .none || wanted.rawValue > use.rawValue {
            change(to: wanted)
        }
        settle()
    }

    private func change(to wanted: Use) {
        guard wanted != use else { return }
        use = wanted
        changes += 1
        isSettled = false
        apply(wanted) { [weak self, changes] in
            guard let self, changes == self.changes else { return }
            isSettled = true
            settle()
        }
    }

    private func settle() {
        guard isSettled else { return }
        let ready = waiting
        waiting = []
        ready.forEach { $0() }
    }

    private static func systemIsPlaying() -> Bool {
        #if os(iOS)
            AVAudioSession.sharedInstance().secondaryAudioShouldBeSilencedHint
        #else
            false
        #endif
    }

    /// The ambient category obeys the silent switch and lets the music of other apps continue.
    private static func systemSession() -> Apply {
        #if os(iOS)
            // The session waits for the audio server, so it stays off the main thread and in order.
            let queue = DispatchQueue(label: "jp.rabe1028.suwop.playback-sound")
            return { use, mixes in
                queue.async {
                    let session = AVAudioSession.sharedInstance()
                    if use == .none {
                        try? session.setActive(false, options: .notifyOthersOnDeactivation)
                        try? session.setCategory(.soloAmbient)
                    } else {
                        try? session.setCategory(.ambient)
                    }
                    DispatchQueue.main.async(execute: mixes)
                    if use == .audible {
                        try? session.setActive(true)
                    }
                }
            }
        #else
            return { _, mixes in mixes() }
        #endif
    }
}
