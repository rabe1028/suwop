import AVFoundation
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor private final class HeldInitializationEffects {
    var firstScan: CheckedContinuation<Void, Never>?
    private var held = false

    func execute(_ operation: ShellOperation) async throws -> JSONValue {
        switch operation.type {
        case "appleScanOpen":
            if !held {
                held = true
                await withCheckedContinuation { firstScan = $0 }
            }
            return try .from(LibrarySnapshot(provider: .apple, scope: "fixture", assets: [], access: .full))
        default: throw SuwopError("Unexpected readiness fixture effect: \(operation.type)")
        }
    }
}

/// Analysis reads the Immich connection from the library, so it waits for the library to settle.
final class LibraryReadinessTests: XCTestCase {
    @MainActor func testOpeningAndShieldingTheLibraryDoNotStartVideoPlaybackServices() throws {
        let root = FixtureCatalog.directory()
        defer { try? FileManager.default.removeItem(at: root) }
        let shell = try AppleShell(
            root: root, operationWorkspaces: OperationWorkspaces(root: root.appendingPathComponent("workspaces"))
        )
        let model = try LibraryModel(
            runtime: RustRuntime(root: root), shell: shell, initialAppleAuthorization: .denied
        ) { _, _ in .null }
        let playback = model.immichLocked.videoPlayer
        let shield = try XCTUnwrap(shell.immichLockedVideoAccess.shieldPlayer)
        XCTAssertFalse(playback.hasPlayerForTesting)
        XCTAssertNil(shield(nil, nil))
        XCTAssertFalse(playback.hasPlayerForTesting)

        let player = playback.player
        XCTAssertTrue(playback.player === player)
        XCTAssertFalse(player.allowsExternalPlayback)
        #if os(iOS)
            XCTAssertFalse(player.usesExternalPlaybackWhileExternalScreenIsActive)
        #endif
        player.isMuted = false
        XCTAssertNil(shield(nil, nil))
        XCTAssertTrue(player.isMuted)
        XCTAssertNil(player.currentItem)
    }

    @MainActor func testSnapshotPublishedBeforeInitialScanResolvesIsNotSettled() async throws {
        let effects = HeldInitializationEffects()
        let model = try LibraryModel(runtime: RustRuntime(root: FixtureCatalog.directory())) {
            try await effects.execute($0)
        }
        XCTAssertFalse(model.settled)
        XCTAssertFalse(model.libraryReady)
        model.send(["type": .string("initialize"), "scope": .string("fixture")])
        try await waitUntil { !model.isBusy && model.libraryReady }
        model.refresh()
        try await waitUntil { effects.firstScan != nil }
        var waited = false
        let waiter = Task { @MainActor in
            await model.untilSettled()
            waited = true
        }
        XCTAssertNotNil(model.view)
        XCTAssertTrue(model.libraryReady)
        XCTAssertFalse(model.settled)
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertFalse(waited)
        effects.firstScan?.resume()
        effects.firstScan = nil
        await waiter.value
        XCTAssertTrue(model.libraryReady)
        XCTAssertTrue(model.settled)
        XCTAssertNil(model.errorMessage)
    }

    @MainActor func testWaitingForTheLibraryEndsWhenCancelled() async throws {
        let model = try LibraryModel(runtime: RustRuntime(root: FixtureCatalog.directory())) { _ in .null }
        let waiter = Task { @MainActor in await model.untilSettled() }
        waiter.cancel()
        await waiter.value
        XCTAssertFalse(model.settled)
    }

    @MainActor private func waitUntil(_ condition: @MainActor () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(10)
        while !condition() {
            guard Date() < deadline else { throw SuwopError("Readiness fixture timed out.") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}

#if os(macOS)
    final class GalleryFrameTests: XCTestCase {
        @MainActor func testCleanupOnlyRemovesAddressDependentGalleryFrames() async throws {
            let domain = "GalleryFrameTests.\(UUID().uuidString)"
            let defaults = try XCTUnwrap(UserDefaults(suiteName: domain))
            defer { defaults.removePersistentDomain(forName: domain) }
            let prefix = "NSWindow Frame SwiftUI.WindowGroup<Suwop.(unknown context at $10aB070)"
            let retained = [
                "NSWindow Frame library-AppWindow-1": "current",
                "\(prefix).SettingsRoot>-1-AppWindow-1": "settings",
                "\(prefix).LibrarySceneRoot>-1-AppWindow-1.extra": "other",
                "\(prefix).LibrarySceneRoot>-1-AppWindow-1\n": "not an exact match",
                "\(prefix).LibrarySceneRoot>-1-AppWindow-🖼": "not a number",
                "NSWindow Frame library-AppWindow-2": "second window",
                "theme": "system",
            ]
            var frames = retained
            frames["\(prefix).LibrarySceneRoot>-1-AppWindow-1"] = "stale"
            frames["\(prefix).LibrarySceneRoot>-2-AppWindow-13"] = "stale"
            // Reproduce the common prefix and suffix of a long-lived installation.
            for index in 0 ..< 1078 {
                let address = String(0x1_0000_0070 + index * 0x4000, radix: 16)
                let name = "Suwop_2.(unknown context at $\(address)).LibrarySceneRoot"
                frames["NSWindow Frame SwiftUI.WindowGroup<\(name)>-1-AppWindow-1"] = "stale"
            }
            defaults.setPersistentDomain(frames, forName: domain)
            let cleanup = GalleryFrames.removeObsoleteFrames(in: domain)
            let active = "NSWindow Frame library-AppWindow-1"
            defaults.set("moved", forKey: active)
            await cleanup.value
            var expected = retained
            expected[active] = "moved"
            XCTAssertEqual(defaults.persistentDomain(forName: domain) as? [String: String], expected)
            await GalleryFrames.removeObsoleteFrames(in: domain).value
            XCTAssertEqual(defaults.persistentDomain(forName: domain) as? [String: String], expected)
        }
    }
#endif
