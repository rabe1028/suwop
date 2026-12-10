import Foundation
import XCTest

extension XCUIElement {
    @MainActor func existsOrWait(timeout: TimeInterval) -> Bool {
        waitUntilPresent(timeout: timeout)
    }

    @MainActor func waitUntilPresent(timeout: TimeInterval) -> Bool {
        waitUntilUI(timeout: timeout) { exists }
    }

    @MainActor func waitUntilReady(timeout: TimeInterval) -> Bool {
        waitUntilUI(timeout: timeout) { exists && isEnabled && isHittable }
    }

    @MainActor func waitUntilAbsent(timeout: TimeInterval) -> Bool {
        waitUntilUI(timeout: timeout) { !exists }
    }
}

@MainActor func waitUntilUI(timeout: TimeInterval, condition: () -> Bool) -> Bool {
    let deadline = ProcessInfo.processInfo.systemUptime + timeout
    var interval: TimeInterval = 0.125
    while !condition() {
        let remaining = deadline - ProcessInfo.processInfo.systemUptime
        guard remaining > 0 else { return false }
        Thread.sleep(forTimeInterval: min(interval, remaining))
        interval = min(interval * 2, 0.5)
    }
    return true
}

@MainActor func waitUntil(_ predicate: NSPredicate, on object: Any? = nil, timeout: TimeInterval) -> Bool {
    waitUntilUI(timeout: timeout) { predicate.evaluate(with: object) }
}
