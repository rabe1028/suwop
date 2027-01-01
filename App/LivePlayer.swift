import Foundation
import Observation
import Photos
import PhotosUI

@Observable @MainActor final class LivePlayer {
    let photo: PHLivePhoto
    let isMuted: Bool
    private(set) var isPlaying = false
    @ObservationIgnored private let holder = UUID()
    @ObservationIgnored private let sound: PlaybackSound
    @ObservationIgnored private var isWanted = false

    init(_ photo: PHLivePhoto, sound: PlaybackSound) {
        self.photo = photo
        self.sound = sound
        isMuted = sound.othersArePlaying()
    }

    func play() {
        isWanted = true
        sound.hold(holder, muted: isMuted) { [weak self] in
            if self?.isWanted == true {
                self?.isPlaying = true
            }
        }
    }

    func stop() {
        isWanted = false
        isPlaying = false
        sound.release(holder)
    }
}

/// Covers the picture only while it moves, so an enlarged picture keeps its detail.
@MainActor final class LiveScreen: NSObject {
    let view = PHLivePhotoView()
    private var live: LivePlayer?
    private var isPlaying = false

    override init() {
        super.init()
        view.isHidden = true
        view.delegate = self
        #if os(iOS)
            view.contentMode = .scaleAspectFit
            view.isUserInteractionEnabled = false
        #else
            view.contentMode = .aspectFit
        #endif
    }

    func show(_ live: LivePlayer?, isPlaying: Bool) {
        if live !== self.live {
            self.live = live
            finish()
            view.livePhoto = live?.photo
            view.isMuted = live?.isMuted == true
        }
        guard isPlaying != self.isPlaying else { return }
        self.isPlaying = isPlaying
        if isPlaying {
            view.isHidden = false
            view.startPlayback(with: .full)
        } else {
            view.stopPlayback()
        }
    }

    private func finish() {
        isPlaying = false
        view.stopPlayback()
        view.isHidden = true
    }
}

extension LiveScreen: PHLivePhotoViewDelegate {
    func livePhotoView(_: PHLivePhotoView, didEndPlaybackWith _: PHLivePhotoViewPlaybackStyle) {
        view.isHidden = true
        if isPlaying {
            isPlaying = false
            live?.stop()
        }
    }
}
