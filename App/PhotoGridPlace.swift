import SuwopShell
import SwiftUI

/// Where a grid is, for gestures. Nothing is drawn from it, so scrolling does not redraw the grid for it.
@MainActor final class PhotoGridPlace {
    nonisolated static let space = "photoGrid"
    var edge: CGFloat = 0
    var pinch: CGPoint?
    var rows: [Int: CGRect] = [:]
    var jump: Task<Void, Never>?
    var choosing: Task<Void, Never>?
    private var sweep: SelectionSweep?
    private var last: Int?
    private var finger = CGPoint.zero
    private var speed: CGFloat = 0
    private var scrolling: Task<Void, Never>?

    func row(at y: CGFloat) -> Int? {
        rows.filter { $0.value.minY <= y }.max { $0.value.minY < $1.value.minY }?.key
    }

    func sweep(
        to place: Int?,
        tile: (Int) -> PhotoTile?,
        isSelected: (PhotoTile) -> Bool,
        select: ([PhotoTile], Bool) -> Void
    ) {
        guard let place, place != last else { return }
        if sweep == nil {
            guard let first = tile(place) else { return }
            sweep = SelectionSweep(start: place, selects: !isSelected(first))
        }
        last = place
        for change in sweep?.move(to: place, tile: tile, isSelected: isSelected) ?? [] {
            select(change.tiles, change.selected)
        }
    }

    func follow(_ finger: CGPoint, height: CGFloat, step: @escaping @MainActor (CGPoint, CGFloat) -> Void) {
        self.finger = finger
        let reach: CGFloat = 70
        speed = if finger.y < reach {
            -min(reach, reach - finger.y) / 5
        } else if finger.y > height - reach {
            min(reach, finger.y - height + reach) / 5
        } else {
            0
        }
        guard speed != 0, scrolling == nil else { return }
        scrolling = Task { [weak self] in
            while let self, speed != 0, !Task.isCancelled {
                step(self.finger, speed)
                try? await Task.sleep(for: .milliseconds(16))
            }
            self?.scrolling = nil
        }
    }

    /// A drag that is taken away while it goes on does not always end.
    func stopChoosing() {
        choosing?.cancel()
        endSweep()
    }

    func endSweep() {
        speed = 0
        scrolling?.cancel()
        scrolling = nil
        sweep = nil
        last = nil
    }
}

#if os(iOS)
    private struct SweepPan: UIGestureRecognizerRepresentable {
        final class Coordinator: NSObject, UIGestureRecognizerDelegate {
            private let converter: CoordinateSpaceConverter
            var begins: @MainActor (CGPoint) -> Bool

            init(converter: CoordinateSpaceConverter, begins: @escaping @MainActor (CGPoint) -> Bool) {
                self.converter = converter
                self.begins = begins
            }

            func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
                guard let pan = recognizer as? UIPanGestureRecognizer else { return true }
                let velocity = pan.velocity(in: pan.view)
                return abs(velocity.x) > abs(velocity.y) && begins(converter.localLocation)
            }
        }

        let enabled: Bool
        let begins: @MainActor (CGPoint) -> Bool
        let moved: @MainActor (CGPoint?) -> Void

        func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator {
            Coordinator(converter: converter, begins: begins)
        }

        func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
            let pan = UIPanGestureRecognizer()
            pan.maximumNumberOfTouches = 1
            pan.delegate = context.coordinator
            return pan
        }

        func updateUIGestureRecognizer(_ pan: UIPanGestureRecognizer, context: Context) {
            pan.isEnabled = enabled
            context.coordinator.begins = begins
        }

        func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
            switch pan.state {
            case .began, .changed: moved(context.converter.localLocation)
            default: moved(nil)
            }
        }
    }
#endif

extension View {
    /// A drag that does not begin on the photos is left to what it began on.
    func onPhotoSweep(
        enabled: Bool,
        pinch: some Gesture,
        begins: @escaping @MainActor (CGPoint) -> Bool,
        moved: @escaping @MainActor (CGPoint?) -> Void
    ) -> some View {
        #if os(iOS)
            simultaneousGesture(pinch).gesture(SweepPan(enabled: enabled, begins: begins, moved: moved))
        #else
            // The photos are buttons, which keep a drag from a gesture without priority.
            // Outside of the pinch, the drag would be reported only after it has ended.
            highPriorityGesture(
                DragGesture(minimumDistance: 6).onChanged { drag in
                    if begins(drag.startLocation) {
                        moved(drag.location)
                    }
                }.onEnded { _ in moved(nil) },
                isEnabled: enabled
            ).simultaneousGesture(pinch)
        #endif
    }
}
