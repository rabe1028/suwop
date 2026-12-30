import AVFoundation
import Foundation

/// The audio session belongs to the whole app. It is changed for the first sound and restored after the last one.
@MainActor final class PlaybackSound {
    static let shared = PlaybackSound(othersArePlaying: systemIsPlaying, activate: systemSession())
    let othersArePlaying: @MainActor () -> Bool
    private let activate: @MainActor (Bool) -> Void
    private var holders: Set<UUID> = []

    init(othersArePlaying: @escaping @MainActor () -> Bool, activate: @escaping @MainActor (Bool) -> Void) {
        self.othersArePlaying = othersArePlaying
        self.activate = activate
    }

    func hold(_ holder: UUID, _ holds: Bool) {
        let wasActive = !holders.isEmpty
        if holds {
            holders.insert(holder)
        } else {
            holders.remove(holder)
        }
        if wasActive == holders.isEmpty {
            activate(!wasActive)
        }
    }

    private static func systemIsPlaying() -> Bool {
        #if os(iOS)
            AVAudioSession.sharedInstance().secondaryAudioShouldBeSilencedHint
        #else
            false
        #endif
    }

    /// The ambient category obeys the silent switch and lets the music of other apps continue.
    private static func systemSession() -> @MainActor (Bool) -> Void {
        #if os(iOS)
            // Activation waits for the audio server, so it stays off the main thread and in order.
            let queue = DispatchQueue(label: "jp.rabe1028.suwop.playback-sound")
            return { active in
                queue.async {
                    let session = AVAudioSession.sharedInstance()
                    if active {
                        try? session.setCategory(.ambient)
                        try? session.setActive(true)
                    } else {
                        try? session.setActive(false, options: .notifyOthersOnDeactivation)
                        try? session.setCategory(.soloAmbient)
                    }
                }
            }
        #else
            return { _ in }
        #endif
    }
}
