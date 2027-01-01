import SwiftUI
import VisionKit

struct LiveTextButton: View {
    @Bindable var liveText: LiveText

    var body: some View {
        Button { liveText.isHighlighted.toggle() } label: {
            ViewerSymbol("text.viewfinder").foregroundStyle(liveText.isHighlighted ? Color.accentColor : .white)
        }
        .buttonStyle(.plain)
        .glassEffect(.regular.interactive(), in: .circle)
        .accessibilityLabel(liveText.isHighlighted ? "文字と被写体の強調表示を終了" : "写真の文字と被写体を調べる")
        .accessibilityAddTraits(liveText.isHighlighted ? .isSelected : [])
        .accessibilityIdentifier("viewerLiveText")
    }
}

#if os(iOS)
    @MainActor final class PictureText: NSObject {
        private let interaction = ImageAnalysisInteraction()
        private weak var picture: UIImageView?
        private weak var liveText: LiveText?
        private lazy var reader = PictureReader { [weak self] in self?.show($0) }

        init(on picture: UIImageView) {
            self.picture = picture
            super.init()
            interaction.delegate = self
            interaction.preferredInteractionTypes = .automatic
            // The system button grows with the enlarged picture, so the viewer has its own.
            interaction.isSupplementaryInterfaceHidden = true
            picture.addInteraction(interaction)
        }

        func follow(_ liveText: LiveText?, isHighlighted: Bool) {
            self.liveText = liveText
            reader.follow(picture?.image, for: liveText)
            highlight(isHighlighted)
        }

        func stop() {
            reader.stop()
        }

        private func show(_ analysis: ImageAnalysis?) {
            if interaction.hasActiveTextSelection {
                interaction.resetTextSelection()
            }
            interaction.analysis = analysis
            picture?.isUserInteractionEnabled = analysis != nil
            highlight(liveText?.isHighlighted == true)
        }

        private func highlight(_ isHighlighted: Bool) {
            let highlights = isHighlighted && interaction.analysis != nil
            if interaction.selectableItemsHighlighted != highlights {
                interaction.selectableItemsHighlighted = highlights
                if !highlights {
                    interaction.resetTextSelection()
                }
            }
        }
    }

    extension PictureText: ImageAnalysisInteractionDelegate {
        /// Without the highlight, text would take the double tap that zooms.
        func interaction(
            _ interaction: ImageAnalysisInteraction,
            shouldBeginAt _: CGPoint,
            for _: ImageAnalysisInteraction.InteractionTypes
        ) -> Bool {
            interaction.selectableItemsHighlighted
        }
    }

    extension PictureText: UIGestureRecognizerDelegate {
        func gestureRecognizer(_: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            !LiveText.takesTouch(
                isHighlighted: interaction.selectableItemsHighlighted,
                isOnItem: interaction.hasInteractiveItem(at: touch.location(in: picture)),
                hasSelection: interaction.hasActiveTextSelection
            )
        }
    }
#else
    /// Lies over the picture at its size on screen: AppKit does not follow a scaled SwiftUI view.
    struct PictureText: NSViewRepresentable {
        let image: NSImage
        let liveText: LiveText?
        let isHighlighted: Bool

        func makeNSView(context _: Context) -> PictureTextView {
            PictureTextView()
        }

        func updateNSView(_ view: PictureTextView, context _: Context) {
            view.follow(liveText, image: image, isHighlighted: isHighlighted)
        }

        static func dismantleNSView(_ view: PictureTextView, coordinator _: ()) {
            view.stop()
        }
    }

    final class PictureTextView: NSView {
        private let overlay = ImageAnalysisOverlayView()
        private weak var liveText: LiveText?
        private lazy var reader = PictureReader { [weak self] in self?.show($0) }

        init() {
            super.init(frame: .zero)
            overlay.preferredInteractionTypes = .automatic
            overlay.isSupplementaryInterfaceHidden = true
            overlay.autoresizingMask = [.width, .height]
            addSubview(overlay)
        }

        @available(*, unavailable)
        required init?(coder _: NSCoder) {
            nil
        }

        func follow(_ liveText: LiveText?, image: NSImage, isHighlighted: Bool) {
            self.liveText = liveText
            reader.follow(image, for: liveText)
            highlight(isHighlighted)
        }

        func stop() {
            reader.stop()
        }

        override func layout() {
            super.layout()
            overlay.setContentsRectNeedsUpdate()
        }

        override func hitTest(_ point: NSPoint) -> NSView? {
            let takes = LiveText.takesTouch(
                isHighlighted: overlay.selectableItemsHighlighted,
                isOnItem: overlay.hasInteractiveItem(at: overlay.convert(point, from: superview)),
                hasSelection: overlay.hasActiveTextSelection
            )
            return takes ? super.hitTest(point) : nil
        }

        private func show(_ analysis: ImageAnalysis?) {
            overlay.resetSelection()
            overlay.analysis = analysis
            highlight(liveText?.isHighlighted == true)
        }

        private func highlight(_ isHighlighted: Bool) {
            let highlights = isHighlighted && overlay.analysis != nil
            if overlay.selectableItemsHighlighted != highlights {
                overlay.selectableItemsHighlighted = highlights
                if !highlights {
                    overlay.resetSelection()
                }
            }
        }
    }
#endif
