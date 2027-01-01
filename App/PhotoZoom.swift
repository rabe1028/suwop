import SuwopShell
import SwiftUI

extension EnvironmentValues {
    @Entry var photoZoom: Namespace.ID?
}

extension View {
    func photoViewer(_ request: Binding<ViewerRequest?>, model: LibraryModel, sceneID: String) -> some View {
        modifier(PhotoViewerPresentation(request: request, model: model, sceneID: sceneID))
    }

    func photoZoomSource(_ place: PhotoZoomPlace?) -> some View {
        modifier(PhotoZoomSource(place: place))
    }

    func photoZoomTransition(from place: PhotoZoomPlace) -> some View {
        modifier(PhotoZoomTransition(place: place))
    }

    func tabBarHidden(_ hidden: Bool) -> some View {
        #if os(iOS)
            toolbarVisibility(hidden ? .hidden : .automatic, for: .tabBar)
        #else
            self
        #endif
    }
}

/// A search can show one photo twice, among its matches and among the photos with similar content.
struct PhotoZoomPlace: Hashable {
    let photo: Int64?
    let related: Bool
}

private struct PhotoViewerPresentation: ViewModifier {
    @Binding var request: ViewerRequest?
    let model: LibraryModel
    let sceneID: String
    #if os(iOS)
        @Namespace private var zoom
    #else
        @State private var window = CGSize.zero
    #endif

    func body(content: Content) -> some View {
        #if os(iOS)
            content.environment(\.photoZoom, zoom)
                .fullScreenCover(item: $request) { request in
                    screen(request).environment(\.photoZoom, zoom)
                }
        #else
            content
                .onGeometryChange(for: CGSize.self) { geometry in
                    let covered = geometry.safeAreaInsets
                    return CGSize(
                        width: geometry.size.width + covered.leading + covered.trailing,
                        height: geometry.size.height + covered.top + covered.bottom
                    )
                } action: { window = $0 }
                .sheet(item: $request) { request in
                    screen(request)
                        .frame(idealWidth: window.width, idealHeight: window.height)
                        .presentationSizing(.fitted)
                }
        #endif
    }

    @ViewBuilder private func screen(_ opened: ViewerRequest) -> some View {
        if let slideshow = opened.slideshow {
            SlideshowView(model: model, photos: slideshow, at: opened.tile) { _ in request = nil }
        } else {
            PhotoViewer(model: model, request: opened, sceneID: sceneID)
        }
    }
}

private struct PhotoZoomSource: ViewModifier {
    let place: PhotoZoomPlace?
    @Environment(\.photoZoom) private var zoom

    func body(content: Content) -> some View {
        #if os(iOS)
            if let zoom, let place {
                content.matchedTransitionSource(id: place, in: zoom)
            } else {
                content
            }
        #else
            content
        #endif
    }
}

private struct PhotoZoomTransition: ViewModifier {
    let place: PhotoZoomPlace
    @Environment(\.photoZoom) private var zoom

    func body(content: Content) -> some View {
        #if os(iOS)
            if let zoom {
                content
                    .gesture(SidewaysDrag())
                    .navigationTransition(.zoom(sourceID: place, in: zoom))
            } else {
                content
            }
        #else
            content
        #endif
    }
}

#if os(iOS)
    /// The system closes a zoomed view with any drag to the right that no scroll view takes at that moment,
    /// such as a quick return to the photo before or a flick at the start of the filmstrip.
    /// A drag down or from the edge of the screen still closes it.
    private struct SidewaysDrag: UIGestureRecognizerRepresentable {
        final class Coordinator: NSObject, UIGestureRecognizerDelegate {
            private static let screenEdge: CGFloat = 24

            func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
                guard let pan = recognizer as? UIPanGestureRecognizer else { return true }
                let velocity = pan.velocity(in: pan.view)
                let start = pan.location(in: pan.view).x - pan.translation(in: pan.view).x
                return start > Self.screenEdge && velocity.x > abs(velocity.y)
            }

            func gestureRecognizer(
                _ drag: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
            ) -> Bool {
                isInside(drag, other)
            }

            func gestureRecognizer(
                _ drag: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer
            ) -> Bool {
                !isInside(drag, other)
            }

            private func isInside(_ drag: UIGestureRecognizer, _ other: UIGestureRecognizer) -> Bool {
                guard let screen = drag.view, let view = other.view else { return false }
                return view !== screen && view.isDescendant(of: screen)
            }
        }

        func makeCoordinator(converter _: CoordinateSpaceConverter) -> Coordinator {
            Coordinator()
        }

        func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
            let pan = UIPanGestureRecognizer()
            pan.delegate = context.coordinator
            return pan
        }
    }
#endif
