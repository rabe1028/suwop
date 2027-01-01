import AVFoundation
import os
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PageOriginalsTests: XCTestCase {
    private let root = FixtureCatalog.directory()

    func testPageKeepsItsOwnCopyUntilItIsDiscarded() async throws {
        let originals = try await PageOriginals(plan([movie()]), in: workspaces())
        let copy = try XCTUnwrap(originals.files.first)
        try FileManager.default.removeItem(at: movie())
        guard case let .movie(item, repeats) = try await originals.content() else {
            return XCTFail("The original is a video")
        }
        XCTAssertFalse(repeats)
        XCTAssertEqual((item.asset as? AVURLAsset)?.url, copy)
        XCTAssertTrue(FileManager.default.fileExists(atPath: copy.path))
        originals.discard()
        XCTAssertFalse(FileManager.default.fileExists(atPath: copy.path))
        XCTAssertEqual(try leftovers(), [])
    }

    func testCopyThatFailsLeavesNothingBehind() async throws {
        let missing = root.appendingPathComponent("missing.mov")
        do {
            _ = try await PageOriginals(plan([movie(), missing]), in: workspaces())
            XCTFail("A missing original must not play")
        } catch {}
        XCTAssertEqual(try leftovers(), [])
    }

    func testIncompleteOriginalsAreRefused() async throws {
        let workspaces = try workspaces()
        for (kind, files) in try [(PlaybackKind.live, [movie()]), (.video, [])] {
            let originals = try await PageOriginals(plan(files, kind: kind), in: workspaces)
            do {
                _ = try await originals.content()
                XCTFail("Incomplete originals must not play")
            } catch {}
            originals.discard()
        }
    }

    func testOriginalsGoToThePageThatWaitsForThem() async throws {
        let playback = SystemPlayback()
        let epoch = ContentPresentationEpoch()
        let context = epoch.beginWorkflow()
        var received: [PlaybackPlan] = []
        playback.handOver = { received.append($0) }
        try await playback.present(plan([movie()]), context: context)
        XCTAssertEqual(received.map(\.sourceKeys), [[DatedLibrary.key(0)]])
        epoch.invalidateProtection()
        do {
            try await playback.present(plan([movie()]), context: context)
            XCTFail("Originals must not be handed over after the access changed")
        } catch {}
        XCTAssertEqual(received.count, 1)
    }

    func testProgressCountsAllFilesAndNeverRepeatsItself() {
        let reports = OSAllocatedUnfairLock(initialState: [Double]())
        let meter = DownloadMeter { fraction in reports.withLock { $0.append(fraction) } }
        let (image, video) = (UUID(), UUID())
        meter.receive(image, received: 50, expected: 100)
        meter.receive(image, received: 50, expected: 100)
        meter.receive(video, received: 0, expected: 300)
        meter.receive(video, received: 300, expected: 300)
        meter.receive(image, received: 100, expected: 100)
        XCTAssertEqual(reports.withLock { $0 }, [0.5, 0.12, 0.87, 1])
    }

    func testProgressStaysOpenWhileASizeIsUnknown() {
        let reports = OSAllocatedUnfairLock(initialState: [Double]())
        let meter = DownloadMeter { fraction in reports.withLock { $0.append(fraction) } }
        meter.receive(UUID(), received: 50, expected: -1)
        meter.receive(UUID(), received: 50, expected: 100)
        XCTAssertEqual(reports.withLock { $0 }, [])
    }

    private func movie() throws -> URL {
        let copy = root.appendingPathComponent("original.mov")
        if !FileManager.default.fileExists(atPath: copy.path) {
            try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: PrivateVideoFixture.mediaURL(container: "mov"), to: copy)
        }
        return copy
    }

    private func plan(_ files: [URL], kind: PlaybackKind = .video) -> PlaybackPlan {
        PlaybackPlan(files: files.map(\.path), kind: kind, name: "original", sourceKeys: [DatedLibrary.key(0)])
    }

    private func workspaces() throws -> OperationWorkspaces {
        try OperationWorkspaces(root: root.appendingPathComponent("workspaces"))
    }

    private func leftovers() throws -> [String] {
        try FileManager.default.contentsOfDirectory(atPath: root.appendingPathComponent("workspaces").path)
            .filter { !$0.hasPrefix(".") }
    }
}
