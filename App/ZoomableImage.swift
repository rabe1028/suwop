import AVFoundation
import SwiftUI

struct ZoomableImage {
    let image: PlatformImage
    let label: String
    let identifier: String
    let tapped: @MainActor () -> Void
    let zoomed: @MainActor (Bool) -> Void
    /// Gets the pixels that the longer side takes on screen after each change of size.
    var magnified: @MainActor (CGFloat) -> Void = { _ in }
    var liveText: LiveText?
    var isTextHighlighted = false
    var movie: AVPlayer?
    var live: LivePlayer?
    /// Read here, because the views below do not observe the player.
    var isLivePlaying = false
    /// Nil unless the picture moves while it is held.
    var pressed: (@MainActor (Bool) -> Void)?
}

#if os(iOS)
    extension ZoomableImage: UIViewRepresentable {
        func makeUIView(context _: Context) -> ZoomView {
            ZoomView()
        }

        func updateUIView(_ view: ZoomView, context _: Context) {
            view.tapped = tapped
            view.zoomed = zoomed
            view.magnified = magnified
            view.display(image, label: label, identifier: identifier)
            view.screen.show(movie)
            view.live.show(live, isPlaying: isLivePlaying)
            view.pressed = pressed
            view.text.follow(liveText, isHighlighted: isTextHighlighted)
        }

        static func dismantleUIView(_ view: ZoomView, coordinator _: ()) {
            view.text.stop()
            view.screen.show(nil)
            view.live.show(nil, isPlaying: false)
        }
    }

    final class ZoomView: UIScrollView, UIScrollViewDelegate {
        var tapped: @MainActor () -> Void = {}
        var zoomed: @MainActor (Bool) -> Void = { _ in }
        var magnified: @MainActor (CGFloat) -> Void = { _ in }
        private(set) lazy var text = PictureText(on: picture)
        var pressed: (@MainActor (Bool) -> Void)? {
            didSet { press.isEnabled = pressed != nil }
        }

        let screen = MovieScreen()
        let live = LiveScreen()
        private let press = UILongPressGestureRecognizer()
        private let picture = UIImageView()
        private var page = CGSize.zero
        private let shield = ViewerDismissalShield()
        /// A picture that fits its page leaves every drag to the pager and to the gestures that close the viewer.
        private var enlarged = false {
            didSet {
                isScrollEnabled = enlarged
                shield.isEnabled = enlarged
            }
        }

        init() {
            super.init(frame: .zero)
            delegate = self
            maximumZoomScale = 6
            isScrollEnabled = false
            showsVerticalScrollIndicator = false
            showsHorizontalScrollIndicator = false
            contentInsetAdjustmentBehavior = .never
            decelerationRate = .fast
            addSubview(picture)
            for surface in [live.view, screen] {
                surface.autoresizingMask = [.flexibleWidth, .flexibleHeight]
                picture.addSubview(surface)
            }
            picture.isAccessibilityElement = true
            picture.accessibilityTraits = .image
            picture.accessibilityCustomActions = [
                UIAccessibilityCustomAction(name: "拡大・縮小") { [weak self] _ in
                    guard let self else { return false }
                    toggleZoom(at: CGPoint(x: picture.bounds.midX, y: picture.bounds.midY))
                    return true
                },
            ]
            let double = UITapGestureRecognizer(target: self, action: #selector(doubleTapped))
            double.numberOfTapsRequired = 2
            let single = UITapGestureRecognizer(target: self, action: #selector(singleTapped))
            single.require(toFail: double)
            double.delegate = text
            single.delegate = text
            addGestureRecognizer(double)
            addGestureRecognizer(single)
            press.addTarget(self, action: #selector(held))
            press.minimumPressDuration = 0.25
            press.delegate = text
            press.isEnabled = false
            addGestureRecognizer(press)
            shield.attach(to: self)
        }

        @available(*, unavailable)
        required init?(coder _: NSCoder) {
            nil
        }

        func display(_ image: UIImage, label: String, identifier: String) {
            picture.accessibilityLabel = label
            picture.accessibilityIdentifier = identifier
            guard picture.image !== image else { return }
            picture.image = image
            if !enlarged {
                page = .zero
            }
            setNeedsLayout()
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            if page != bounds.size {
                fit()
            }
            center()
        }

        private func fit() {
            guard let size = picture.image?.size, size.width > 0, size.height > 0, bounds.width > 0 else { return }
            page = bounds.size
            zoomScale = 1
            let ratio = min(bounds.width / size.width, bounds.height / size.height)
            picture.frame = CGRect(x: 0, y: 0, width: size.width * ratio, height: size.height * ratio)
            contentSize = picture.frame.size
        }

        private func center() {
            let side = max(0, (bounds.width - contentSize.width) / 2)
            let top = max(0, (bounds.height - contentSize.height) / 2)
            let next = UIEdgeInsets(top: top, left: side, bottom: top, right: side)
            if contentInset != next {
                contentInset = next
            }
        }

        func viewForZooming(in _: UIScrollView) -> UIView? {
            picture
        }

        func scrollViewDidZoom(_: UIScrollView) {
            center()
            if enlarged != (zoomScale > 1.01) {
                enlarged.toggle()
                zoomed(enlarged)
            }
        }

        func scrollViewDidEndZooming(_: UIScrollView, with _: UIView?, atScale _: CGFloat) {
            if enlarged {
                magnified(max(picture.frame.width, picture.frame.height) * traitCollection.displayScale)
            }
        }

        @objc private func singleTapped() {
            tapped()
        }

        @objc private func held(_ gesture: UILongPressGestureRecognizer) {
            switch gesture.state {
            case .began: pressed?(true)
            case .ended, .cancelled, .failed: pressed?(false)
            default: break
            }
        }

        @objc private func doubleTapped(_ gesture: UITapGestureRecognizer) {
            toggleZoom(at: gesture.location(in: picture))
        }

        private func toggleZoom(at point: CGPoint) {
            guard zoomScale <= 1.01, picture.bounds.width > 0, picture.bounds.height > 0 else {
                setZoomScale(1, animated: true)
                return
            }
            let filling = max(bounds.width / picture.bounds.width, bounds.height / picture.bounds.height)
            let scale = min(maximumZoomScale, max(2, filling))
            let size = CGSize(width: bounds.width / scale, height: bounds.height / scale)
            let origin = CGPoint(x: point.x - size.width / 2, y: point.y - size.height / 2)
            zoom(to: CGRect(origin: origin, size: size), animated: true)
        }
    }

    /// Recognizes every drag and pinch on an enlarged picture, so the gestures that close the viewer give way.
    @MainActor private final class ViewerDismissalShield: NSObject, UIGestureRecognizerDelegate {
        private let gestures = [UIPanGestureRecognizer(), UIPinchGestureRecognizer()]
        var isEnabled = false {
            didSet { gestures.forEach { $0.isEnabled = isEnabled } }
        }

        func attach(to view: UIView) {
            for gesture in gestures {
                gesture.isEnabled = isEnabled
                gesture.cancelsTouchesInView = false
                gesture.delegate = self
                view.addGestureRecognizer(gesture)
            }
        }

        func gestureRecognizer(
            _: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool {
            other.view is UIScrollView
        }

        func gestureRecognizer(
            _ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
        ) -> Bool {
            guard let presented = other.view, !(presented is UIScrollView),
                  !(presented is UIWindow) else { return false }
            return gesture.view?.isDescendant(of: presented) == true
        }
    }
#else
    extension ZoomableImage: View {
        var body: some View {
            MagnifiedImage(picture: self)
        }
    }

    private struct MagnifiedImage: View {
        private enum Hold {
            case still
            case moved
        }

        let picture: ZoomableImage
        @State private var page = CGSize.zero
        @State private var scale: CGFloat = 1
        @State private var settledScale: CGFloat = 1
        @State private var offset = CGSize.zero
        @State private var settledOffset = CGSize.zero
        @GestureState private var hold: Hold?
        @State private var isHeld = false
        @Environment(\.displayScale) private var displayScale

        var body: some View {
            GeometryReader { geometry in
                let size = geometry.size
                platformImage(picture.image).resizable().scaledToFit()
                    .frame(width: size.width, height: size.height)
                    .scaleEffect(scale).offset(offset)
                    .gesture(MagnifyGesture().onChanged { value in
                        scale = min(6, max(1, settledScale * value.magnification))
                        offset = bounded(settledOffset, in: size)
                    }.onEnded { _ in settle(in: size) })
                    .simultaneousGesture(DragGesture().onChanged { value in
                        guard scale > 1 else { return }
                        offset = bounded(CGSize(
                            width: settledOffset.width + value.translation.width,
                            height: settledOffset.height + value.translation.height
                        ), in: size)
                    }.onEnded { _ in settle(in: size) })
                    .task(id: hold) { await follow(hold) }
                    .onChange(of: isHeld) { _, isHeld in picture.pressed?(isHeld) }
                    .onTapGesture(count: 2) { toggleZoom(in: size) }
                    .onTapGesture { picture.tapped() }
                    .simultaneousGesture(
                        DragGesture(minimumDistance: 0).updating($hold) { value, hold, _ in
                            let distance = hypot(value.translation.width, value.translation.height)
                            hold = hold == .moved || distance > 10 ? .moved : .still
                        },
                        isEnabled: picture.pressed != nil
                    )
                    .overlay {
                        ZStack {
                            LiveSurface(live: picture.live, isPlaying: picture.isLivePlaying)
                            MovieSurface(movie: picture.movie)
                        }
                        .frame(width: shown(in: size).width, height: shown(in: size).height)
                        .offset(offset)
                        .allowsHitTesting(false)
                    }
                    .overlay {
                        PictureText(
                            image: picture.image, liveText: picture.liveText, isHighlighted: picture.isTextHighlighted
                        )
                        .frame(width: shown(in: size).width, height: shown(in: size).height)
                        .offset(offset)
                        .allowsHitTesting(picture.isTextHighlighted)
                    }
                    .onAppear { page = size }
                    .onChange(of: size) { _, size in page = size }
            }
            .clipped()
            .onChange(of: scale > 1) { _, enlarged in picture.zoomed(enlarged) }
            .accessibilityElement()
            .accessibilityAddTraits(.isImage)
            .accessibilityLabel(picture.label)
            .accessibilityIdentifier(picture.identifier)
            .accessibilityAction(named: "拡大・縮小") { toggleZoom(in: page) }
        }

        /// A long press gesture would keep a double click from the picture.
        private func follow(_ hold: Hold?) async {
            switch hold {
            case .still:
                try? await Task.sleep(for: .milliseconds(250))
                if !Task.isCancelled {
                    isHeld = true
                }
            case .moved: break
            case nil: isHeld = false
            }
        }

        private func toggleZoom(in page: CGSize) {
            withAnimation {
                scale = scale > 1 ? 1 : 2.5
                offset = .zero
            }
            settle(in: page)
        }

        private func settle(in page: CGSize) {
            settledScale = scale
            settledOffset = offset
            if scale > 1 {
                let shown = shown(in: page)
                picture.magnified(max(shown.width, shown.height) * displayScale)
            }
        }

        private func shown(in page: CGSize) -> CGSize {
            let image = picture.image.size
            guard image.width > 0, image.height > 0 else { return .zero }
            let ratio = min(page.width / image.width, page.height / image.height) * scale
            return CGSize(width: image.width * ratio, height: image.height * ratio)
        }

        private func bounded(_ value: CGSize, in page: CGSize) -> CGSize {
            let shown = shown(in: page)
            let width = max(0, (shown.width - page.width) / 2)
            let height = max(0, (shown.height - page.height) / 2)
            return CGSize(
                width: min(width, max(-width, value.width)),
                height: min(height, max(-height, value.height))
            )
        }
    }
#endif
