import Darwin
import Foundation
import os
import SuwopShell
import UIKit

struct GalleryMark: Codable {
    let time: Double
    let footprint: UInt64
    let cpu: Double

    init() throws {
        time = ProcessInfo.processInfo.systemUptime
        footprint = Footprint.read()
        var value = timespec()
        guard footprint > 0, clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &value) == 0 else {
            throw SuwopError("Process measurement unavailable")
        }
        cpu = Double(value.tv_sec) + Double(value.tv_nsec) / 1e9
    }
}

final class Footprint: Sendable {
    private let peak = OSAllocatedUnfairLock(initialState: UInt64(0))

    static func read() -> UInt64 {
        var info = task_vm_info_data_t()
        let capacity = MemoryLayout.size(ofValue: info) / MemoryLayout<integer_t>.stride
        var size = mach_msg_type_number_t(capacity)
        let status = withUnsafeMutablePointer(to: &info) {
            $0.withMemoryRebound(to: integer_t.self, capacity: capacity) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &size)
            }
        }
        return status == KERN_SUCCESS ? info.phys_footprint : 0
    }

    func monitor() -> Task<Void, Never> {
        Task.detached { [peak] in
            while !Task.isCancelled {
                let bytes = Footprint.read()
                peak.withLock { $0 = bytes == 0 ? UInt64.max : max(bytes, $0) }
                do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
            }
        }
    }

    func maximum() throws -> UInt64 {
        let bytes = peak.withLock { $0 }
        guard bytes > 0, bytes < UInt64.max else { throw SuwopError("Footprint sampling failed") }
        return bytes
    }
}

@MainActor enum GalleryTiles {
    static var first: GalleryMark?
    static var lastID: String?
    static var reachedEnd = false

    static func appeared(_ id: String) {
        if first == nil {
            first = try? GalleryMark()
        }
        if id == lastID {
            reachedEnd = true
        }
    }

    private static func grid(in view: UIView) -> UIScrollView? {
        if let scroll = view as? UIScrollView, scroll.contentSize.height > 10 * scroll.bounds.height {
            return scroll
        }
        for child in view.subviews {
            if let match = grid(in: child) {
                return match
            }
        }
        return nil
    }

    static func scroll(to id: String?, waitForEnd: Bool = true) async throws {
        lastID = id
        guard let window = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.keyWindow }).first,
              let scroll = grid(in: window) else { throw SuwopError("Grid unavailable") }
        let top = -scroll.adjustedContentInset.top
        for step in 0 ... 320 {
            let end = scroll.contentSize.height - scroll.bounds.height + scroll.adjustedContentInset.bottom
            scroll.setContentOffset(CGPoint(x: 0, y: top + (end - top) * CGFloat(step) / 320), animated: false)
            try await Task.sleep(for: .milliseconds(16))
        }
        // During an initial scan there is no fixed last tile.
        guard waitForEnd else { return }
        let stopped = ContinuousClock.now
        while !reachedEnd {
            if stopped.duration(to: .now) > .seconds(10) {
                throw SuwopError("Grid did not settle")
            }
            let end = scroll.contentSize.height - scroll.bounds.height + scroll.adjustedContentInset.bottom
            scroll.setContentOffset(CGPoint(x: 0, y: end), animated: false)
            try await Task.sleep(for: .milliseconds(16))
        }
    }
}
