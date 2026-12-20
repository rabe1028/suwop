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
