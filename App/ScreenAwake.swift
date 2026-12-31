import Foundation
#if os(iOS)
    import UIKit
#endif

/// The setting belongs to the whole app, and two windows can show a slideshow at once.
@MainActor final class ScreenAwake {
    static let shared = ScreenAwake(keepAwake: systemSetting())
    private let keepAwake: @MainActor (Bool) -> Void
    private var holders: Set<UUID> = []

    init(keepAwake: @escaping @MainActor (Bool) -> Void) {
        self.keepAwake = keepAwake
    }

    func hold(_ holder: UUID, _ holds: Bool) {
        let wasAwake = !holders.isEmpty
        if holds {
            holders.insert(holder)
        } else {
            holders.remove(holder)
        }
        if wasAwake == holders.isEmpty {
            keepAwake(!wasAwake)
        }
    }

    private static func systemSetting() -> @MainActor (Bool) -> Void {
        #if os(iOS)
            return { UIApplication.shared.isIdleTimerDisabled = $0 }
        #else
            var activity: (any NSObjectProtocol)?
            return { awake in
                if let current = activity {
                    ProcessInfo.processInfo.endActivity(current)
                }
                activity = awake ? ProcessInfo.processInfo.beginActivity(
                    options: [.userInitiated, .idleDisplaySleepDisabled], reason: "Slideshow"
                ) : nil
            }
        #endif
    }
}
