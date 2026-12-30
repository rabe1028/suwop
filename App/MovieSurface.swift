import AVFoundation
import PhotosUI
import SwiftUI

#if os(iOS)
    /// Lies on the picture that it moves, so it turns, zooms and closes together with the page.
    final class MovieScreen: UIView {
        override static var layerClass: AnyClass {
            AVPlayerLayer.self
        }

        init() {
            super.init(frame: .zero)
            isUserInteractionEnabled = false
            (layer as? AVPlayerLayer)?.videoGravity = .resizeAspect
        }

        @available(*, unavailable)
        required init?(coder _: NSCoder) {
            nil
        }

        func show(_ movie: AVPlayer?) {
            guard let layer = layer as? AVPlayerLayer, layer.player !== movie else { return }
            layer.player = movie
            isHidden = movie == nil
        }
    }
#else
    struct LiveSurface: NSViewRepresentable {
        let live: LivePlayer?
        let isPlaying: Bool

        func makeCoordinator() -> LiveScreen {
            LiveScreen()
        }

        func makeNSView(context: Context) -> PHLivePhotoView {
            context.coordinator.view
        }

        func updateNSView(_: PHLivePhotoView, context: Context) {
            context.coordinator.show(live, isPlaying: isPlaying)
        }

        static func dismantleNSView(_: PHLivePhotoView, coordinator: LiveScreen) {
            coordinator.show(nil, isPlaying: false)
        }
    }

    struct MovieSurface: NSViewRepresentable {
        let movie: AVPlayer?

        func makeNSView(context _: Context) -> MovieScreen {
            MovieScreen()
        }

        func updateNSView(_ view: MovieScreen, context _: Context) {
            view.show(movie)
        }

        static func dismantleNSView(_ view: MovieScreen, coordinator _: ()) {
            view.show(nil)
        }
    }

    final class MovieScreen: NSView {
        private let screen = AVPlayerLayer()

        init() {
            super.init(frame: .zero)
            wantsLayer = true
            screen.videoGravity = .resizeAspect
            layer?.addSublayer(screen)
        }

        @available(*, unavailable)
        required init?(coder _: NSCoder) {
            nil
        }

        func show(_ movie: AVPlayer?) {
            if screen.player !== movie {
                screen.player = movie
                screen.isHidden = movie == nil
            }
        }

        override func layout() {
            super.layout()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            screen.frame = bounds
            CATransaction.commit()
        }
    }
#endif
