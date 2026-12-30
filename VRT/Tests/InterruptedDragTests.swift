import AppKit
import Observation
import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

@Observable @MainActor private final class Stage {
    var takesDrags = true
    var scrolls = true
}

private struct HeldScrubber: View {
    let stage: Stage
    let window: PhotoWindow

    var body: some View {
        TimelineScrubber(window: window, row: 0, lastRow: 100, moving: stage.scrolls) { _ in }
            .disabled(!stage.takesDrags)
    }
}

@MainActor final class InterruptedDragTests: XCTestCase {
    private var window: OffscreenWindow?

    override func tearDown() async throws {
        window?.close()
        window = nil
    }

    func testASweepThatIsTakenAwayStopsScrolling() async throws {
        let place = PhotoGridPlace()
        var steps = 0
        place.follow(CGPoint(x: 40, y: 295), height: 300) { _, _ in steps += 1 }
        try await eventually { steps > 3 }

        place.stopChoosing()
        let before = steps
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(steps, before)
    }

    func testTheHandleHidesAfterItsDragWasTakenAway() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let stage = Stage()
        window = try await OffscreenWindow(HeldScrubber(stage: stage, window: opened(library)))
        try await Task.sleep(for: .milliseconds(500))
        try window?.send(.leftMouseDown, at: CGPoint(x: 278, y: 26))
        try window?.send(.leftMouseDragged, at: CGPoint(x: 278, y: 120))
        stage.scrolls = false
        try await Task.sleep(for: .seconds(2.5))
        XCTAssertTrue(try drawsHandle(), "A held handle stays")

        stage.takesDrags = false
        try await Task.sleep(for: .seconds(2.5))
        XCTAssertFalse(try drawsHandle())
    }

    func testReadsThatWereCalledOffAllStop() async {
        let reads = OrderedReads()
        let (asked, ask) = AsyncStream.makeStream(of: Void.self)
        var stopped: [Bool] = []
        await withCheckedContinuation { finished in
            reads.add {
                ask.yield()
                try? await Task.sleep(for: .seconds(5))
                stopped.append(Task.isCancelled)
                finished.resume()
            }
            reads.add { stopped.append(false) }
            Task {
                for await _ in asked {
                    reads.cancel()
                    ask.finish()
                }
            }
        }
        XCTAssertEqual(stopped, [true])
    }

    private func drawsHandle() throws -> Bool {
        try XCTUnwrap(window).draws()
    }

    private func opened(_ library: DatedLibrary) async throws -> PhotoWindow {
        let window = try library.model.makeWindow(
            GalleryLayout(grouping: .all, spec: BrowserOptions(filter: .all, query: "", sort: .newest)),
            reader: library.query
        )
        await window.open()
        return window
    }
}
