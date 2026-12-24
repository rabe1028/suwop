import AppKit
import SuwopShell
import XCTest

@MainActor private final class ArchiveSheetOutcome {
    var finished = false
    var answer = false
    var error: Error?

    func run(
        _ service: MacImmichArchiveConfirmation,
        prompt: ImmichArchivePrompt,
        context: ContentPresentationContext
    ) {
        Task {
            do {
                answer = try await service.present(prompt, context: context)
            } catch { self.error = error }
            finished = true
        }
    }
}

/// Controls only the native window-state observation, avoiding Dock animation or focus assumptions.
@MainActor private final class ArchiveMiniaturizationWindow: NSWindow {
    var minimizedForTest = false
    override var isMiniaturized: Bool {
        minimizedForTest || super.isMiniaturized
    }
}

/// Component evidence for the real NSAlert sheet and delegate callback. These
/// windows do not require foreground focus and are not physical-device UI proof.
final class ArchiveSceneConfirmationTests: XCTestCase {
    private let scene = "22222222-2222-4222-8222-222222222222"
    private let otherScene = "33333333-3333-4333-8333-333333333333"

    @MainActor func testDelayedCopyConfirmationStaysOnInitiatingWindowOrFailsClosed() {
        let registry = NativeScenePresentationAnchors()
        let owner = window(), other = window()
        defer {
            owner.close()
            other.close()
        }
        let context = ContentPresentationEpoch().beginWorkflow(confirmationSceneID: scene)
        registry.register(sceneID: scene, window: owner)
        other.makeKeyAndOrderFront(nil)
        XCTAssertTrue(registry.confirmationOwner(for: context.confirmationSceneID) === owner)
        owner.orderOut(nil)
        XCTAssertNil(registry.confirmationOwner(for: context.confirmationSceneID))
        registry.unregister(sceneID: scene, window: owner)
        XCTAssertNil(registry.confirmationOwner(for: context.confirmationSceneID))
    }

    @MainActor func testUnregisteredHiddenAndStaleContextOwnersCancelWithoutFallback() async throws {
        let registry = NativeScenePresentationAnchors()
        let service = MacImmichArchiveConfirmation(anchors: registry)
        let epoch = ContentPresentationEpoch()
        let visible = window()
        defer { service.invalidate()
            visible.close()
        }
        let missing = try await service.present(prompt(), context: epoch.beginWorkflow())
        XCTAssertFalse(missing)
        XCTAssertNil(visible.attachedSheet)
        let hidden = window(visible: false)
        defer { hidden.close() }
        registry.register(sceneID: scene, window: hidden)
        let refused = try await service.present(prompt(), context: epoch.beginWorkflow())
        XCTAssertFalse(refused)
        XCTAssertNil(service.currentAlert)
        registry.register(sceneID: scene, window: visible)
        let stale = epoch.beginWorkflow()
        epoch.invalidate()
        let invalidated = try await service.present(prompt(), context: stale)
        XCTAssertFalse(invalidated)
        XCTAssertNil(visible.attachedSheet)
    }

    @MainActor func testExactOwnerReceivesSheetWhileOtherWindowAndWrongUnregisterCannotCaptureIt() async throws {
        let registry = NativeScenePresentationAnchors()
        let service = MacImmichArchiveConfirmation(anchors: registry)
        let owner = window()
        let other = window()
        defer { service.invalidate()
            owner.close()
            other.close()
        }
        registry.register(sceneID: scene, window: owner)
        registry.register(sceneID: otherScene, window: other)
        registry.unregister(sceneID: scene, window: other)
        XCTAssertTrue(registry.window(for: scene) === owner)
        other.makeKeyAndOrderFront(nil)
        let outcome = ArchiveSheetOutcome()
        outcome.run(service, prompt: prompt(), context: ContentPresentationEpoch().beginWorkflow())
        try await wait { service.currentAlert?.window.sheetParent === owner }
        let alert = try XCTUnwrap(service.currentAlert)
        XCTAssertFalse(outcome.finished)
        XCTAssertNil(other.attachedSheet)
        XCTAssertFalse(alert.informativeText.contains("アルバム"))
        XCTAssertTrue(alert.informativeText.contains("選択した項目の Immich の表示先だけを変更します。"))
        XCTAssertTrue(alert.informativeText.contains("関連する写真や動画の表示先は変わりません。"))
        owner.endSheet(alert.window, returnCode: .alertSecondButtonReturn)
        try await wait { outcome.finished }
        XCTAssertEqual(outcome.answer, true)
        XCTAssertNil(outcome.error)
    }

    @MainActor func testSceneCancellationAndOldCompletionCannotAnswerTheNextRealSheet() async throws {
        let registry = NativeScenePresentationAnchors()
        let service = MacImmichArchiveConfirmation(anchors: registry)
        let owner = window()
        let epoch = ContentPresentationEpoch()
        defer { service.invalidate()
            owner.close()
        }
        registry.register(sceneID: scene, window: owner)
        let first = ArchiveSheetOutcome()
        first.run(service, prompt: prompt(), context: epoch.beginWorkflow())
        try await wait { service.currentAlert?.window.sheetParent === owner }
        let oldCompletion = try XCTUnwrap(service.currentCompletion)
        service.invalidate(sceneID: otherScene)
        XCTAssertFalse(first.finished)
        XCTAssertNotNil(service.currentAlert)
        service.invalidate(sceneID: scene)
        try await wait { first.finished && owner.attachedSheet == nil }
        XCTAssertEqual(first.answer, false)
        XCTAssertNil(first.error)
        let next = ArchiveSheetOutcome()
        next.run(service, prompt: prompt(), context: epoch.beginWorkflow())
        try await wait { service.currentAlert?.window.sheetParent === owner }
        let nextAlert = try XCTUnwrap(service.currentAlert)
        oldCompletion(.alertSecondButtonReturn)
        for _ in 0 ..< 3 {
            await Task.yield()
        }
        XCTAssertFalse(next.finished)
        XCTAssertTrue(service.currentAlert === nextAlert)
        owner.endSheet(nextAlert.window, returnCode: .alertFirstButtonReturn)
        try await wait { next.finished }
        XCTAssertEqual(next.answer, false)
        XCTAssertNil(next.error)
    }

    @MainActor func testClosingOwnerCancelsSheetAndAllowsAReplacementOwnerWithoutOldCallback() async throws {
        let registry = NativeScenePresentationAnchors()
        let service = MacImmichArchiveConfirmation(anchors: registry)
        let owner = window()
        let replacement = window()
        let epoch = ContentPresentationEpoch()
        defer { service.invalidate()
            owner.close()
            replacement.close()
        }
        registry.register(sceneID: scene, window: owner)
        let first = ArchiveSheetOutcome()
        first.run(service, prompt: prompt(), context: epoch.beginWorkflow())
        try await wait { service.currentAlert?.window.sheetParent === owner }
        let oldCompletion = try XCTUnwrap(service.currentCompletion)
        owner.close()
        try await wait { first.finished }
        XCTAssertEqual(first.answer, false)
        XCTAssertNil(first.error)
        registry.register(sceneID: scene, window: replacement)
        let next = ArchiveSheetOutcome()
        next.run(service, prompt: prompt(), context: epoch.beginWorkflow())
        try await wait { service.currentAlert?.window.sheetParent === replacement }
        let alert = try XCTUnwrap(service.currentAlert)
        oldCompletion(.alertSecondButtonReturn)
        for _ in 0 ..< 3 {
            await Task.yield()
        }
        XCTAssertFalse(next.finished)
        replacement.endSheet(alert.window, returnCode: .alertSecondButtonReturn)
        try await wait { next.finished }
        XCTAssertEqual(next.answer, true)
        XCTAssertNil(next.error)
    }

    @MainActor func testOwnerMinimizedAfterMountCannotConfirmWhileStillVisible() async throws {
        _ = NSApplication.shared
        let owner = ArchiveMiniaturizationWindow(
            contentRect: NSRect(x: 20, y: 20, width: 420, height: 260),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        owner.isReleasedWhenClosed = false
        owner.orderFront(nil)
        let registry = NativeScenePresentationAnchors()
        registry.register(sceneID: scene, window: owner)
        let service = MacImmichArchiveConfirmation(anchors: registry)
        defer { service.invalidate()
            owner.minimizedForTest = false
            owner.close()
        }
        let outcome = ArchiveSheetOutcome()
        outcome.run(service, prompt: prompt(), context: ContentPresentationEpoch().beginWorkflow())
        try await wait { service.currentAlert?.window.sheetParent === owner }
        let alert = try XCTUnwrap(service.currentAlert)
        XCTAssertFalse(outcome.finished)
        // The mounted NSAlert is real; only isMiniaturized is controlled. This
        // isolates the guard from isVisible, not a claim about physical Dock UI.
        owner.minimizedForTest = true
        XCTAssertTrue(owner.isMiniaturized)
        XCTAssertTrue(owner.isVisible)
        owner.endSheet(alert.window, returnCode: .alertSecondButtonReturn)
        try await wait { outcome.finished }
        XCTAssertFalse(outcome.answer)
        XCTAssertNil(outcome.error)
    }

    @MainActor private func window(visible: Bool = true) -> NSWindow {
        _ = NSApplication.shared
        let result = NSWindow(
            contentRect: NSRect(x: 20, y: 20, width: 420, height: 260),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        result.isReleasedWhenClosed = false
        if visible {
            result.orderFront(nil)
        }
        return result
    }

    private func prompt() -> ImmichArchivePrompt {
        ImmichArchivePrompt(
            from: .timeline,
            generation: 1,
            operationID: "55555555-5555-4555-8555-555555555555",
            sceneID: scene,
            to: .archive
        )
    }

    @MainActor private func wait(_ predicate: @escaping @MainActor () -> Bool) async throws {
        for _ in 0 ..< 500 {
            if predicate() {
                return
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        throw SuwopError("Ordinary archive macOS sheet did not settle")
    }
}
