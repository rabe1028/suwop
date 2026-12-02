@testable import SuwopVRTHost
import UIKit

@MainActor final class SnapshotMount {
    var appeared = false
    private var thumbnailViewport = CGRect.null
    private var thumbnailFrames: [String: CGRect] = [:]
    private var mountedRasters: Set<String> = []

    func observeThumbnail(_ event: VRTThumbnailEvent) {
        switch event {
        case let .viewport(frame): thumbnailViewport = frame
        case let .tileFrame(id, frame): thumbnailFrames[id] = frame
        case let .tileRemoved(id):
            thumbnailFrames.removeValue(forKey: id)
            mountedRasters.remove(id)
        case let .raster(id, visible):
            if visible {
                mountedRasters.insert(id)
            } else {
                mountedRasters.remove(id)
            }
        }
    }

    func thumbnailReadiness(in bounds: CGRect) -> (visible: Bool, missing: [String]) {
        let viewport = bounds.intersection(thumbnailViewport)
        let visible = Set(thumbnailFrames.compactMap { id, frame in
            let clipped = frame.intersection(viewport)
            return clipped.isEmpty ? nil : id
        })
        return (!visible.isEmpty, visible.subtracting(mountedRasters).sorted())
    }

    func wait(for controller: UIViewController, until ready: () -> Bool = { true }) async throws {
        controller.view.setNeedsLayout()
        let deadline = ContinuousClock.now.advanced(by: .seconds(4))
        while ContinuousClock.now < deadline {
            controller.view.layoutIfNeeded()
            if appeared, controller.view.window != nil, ready() {
                return
            }
            try await Task.sleep(for: .milliseconds(16))
        }
        throw MountError.timedOut
    }

    func waitForPresenter(
        _ controller: UIViewController, window: UIWindow, sceneID: String, until ready: () -> Bool = { true }
    ) async throws {
        try await wait(for: controller) {
            NativeScenePresentationAnchors.shared.window(for: sceneID) === window &&
                !window.isHidden && window.windowScene?.activationState == .foregroundActive &&
                controller.viewIfLoaded?.window === window && controller.presentedViewController == nil &&
                !controller.isBeingDismissed && !controller.isBeingPresented &&
                controller.transitionCoordinator == nil &&
                ready()
        }
    }

    enum MountError: LocalizedError {
        case timedOut

        var errorDescription: String? {
            "Snapshot view did not complete its initial layout"
        }
    }
}
