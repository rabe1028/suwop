import Combine
import Foundation
import Photos
import SuwopShell
@testable import SuwopVRTHost
import XCTest

/// Generated catalog and held scan callbacks. No native Photos access.
@MainActor private final class ForegroundAuthorizationFixture {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent("foreground-auth-\(UUID())")
    let runtime: RustRuntime
    let shell: AppleShell
    var model: LibraryModel?
    let asset = StoredAsset(
        appleVisibility: .visible,
        key: AssetKey(provider: .apple, scope: "foreground-generated", assetID: "generated"),
        name: "generated.JPG",
        revision: "generated-1",
        resources: [
            PhotoResource(
                id: "original",
                name: "generated.JPG",
                role: .image,
                sha1: String(repeating: "1", count: 40),
                bytes: 12
            ),
        ],
        inventoryComplete: true
    )
    var authorization: PHAuthorizationStatus = .authorized
    var albumFailure: String?
    var albumReads = 0
    var scans = 0
    var simulatePreview = false
    var heldPreview: CheckedContinuation<Void, Never>?
    var holdScan = false
    var heldScan: CheckedContinuation<LibrarySnapshot, any Error>?
    var requestedPermission = false
    var stateReads = 0
    var history: (() -> Void)?
    private var observation: AnyCancellable?
    var initialAssets: [StoredAsset]?
    private var initialAccess: ScanAccess = .full

    init() throws {
        runtime = try RustRuntime(root: root)
        shell = try AppleShell(root: root)
    }

    func snapshot(_ access: ScanAccess) -> LibrarySnapshot {
        LibrarySnapshot(
            provider: .apple,
            scope: "foreground-generated",
            assets: initialAssets ?? [asset],
            access: access
        )
    }

    func start(
        authorization: PHAuthorizationStatus = .authorized,
        access: ScanAccess = .full,
        initiallyStarted: Bool = true
    ) async throws -> LibraryModel {
        self.authorization = authorization
        initialAccess = access
        _ = try FixtureCatalog(root: root, appleScope: "foreground-generated")
        let library = LibraryModel(
            runtime: runtime,
            shell: shell,
            initialAppleAuthorization: authorization,
            initiallyStarted: initiallyStarted
        ) { [weak self] operation, context in
            guard let self else { throw CancellationError() }
            return try await execute(operation, context: context)
        }
        model = library
        observation = library.$view.compactMap { $0?.appleScope }.filter { $0 == "foreground-generated" }
            .removeDuplicates().sink { [weak self] _ in self?.stateReads += 1 }
        if !initiallyStarted {
            return library
        }
        let requests = try await runtime.update(.object([
            "type": .string("initialize"), "scope": .string("foreground-generated"),
        ]))
        try await EffectBatch.drain(
            requests,
            context: shell.beginWorkflow(),
            execute: { [self] operation, context in
                guard let context else { throw CancellationError() }
                return try await execute(operation, context: context)
            },
            resolve: { [runtime] reply in
                try await runtime.resolve(id: reply.id, value: reply.value, error: reply.failure)
            }
        )
        library.refresh()
        return library
    }

    private func execute(_ operation: ShellOperation, context: ContentPresentationContext) async throws -> JSONValue {
        if operation.type == "appleAlbums" {
            albumReads += 1
            if let albumFailure {
                throw SuwopError(albumFailure)
            }
            return try .from(AlbumSnapshot(access: .full, provider: .apple, scope: "foreground-generated"))
        }
        if operation.type == "appleScanClose" {
            return .null
        }
        if operation.type == "appleScanNext" {
            let _: LibrarySnapshot = try await withCheckedThrowingContinuation { heldScan = $0 }
            return .object(["assets": .array([]), "done": .bool(true)])
        }
        if operation.type == "appleChanges", let history {
            history()
            return .object(["type": .string("unchanged")])
        }
        guard operation.type == "appleScanOpen" else { return try await shell.execute(operation, context: context) }
        let data = operation.data ?? .null
        let permission = try data["permission"].decode(Bool.self)
        requestedPermission = requestedPermission || permission
        if ApplePhotosStore.shouldDeferScan(authorization: authorization, requestPermission: permission) {
            scans += 1
            return .null
        }
        if simulatePreview {
            await withCheckedContinuation { heldPreview = $0 }
            guard case var .object(first) = try JSONValue.from(snapshot(.full)) else { throw CancellationError() }
            first["scan"] = .string("cursor")
            return .object(first)
        }
        scans += 1
        if holdScan {
            let result: LibrarySnapshot = try await withCheckedThrowingContinuation { heldScan = $0 }
            return try .from(result)
        }
        return try firstPage()
    }

    private func firstPage() throws -> JSONValue {
        if history != nil, case var .object(fields) = try JSONValue.from(snapshot(initialAccess)) {
            fields["token"] = .string("test-cursor")
            return .object(fields)
        }
        return try .from(snapshot(initialAccess))
    }
}

final class AppleScanPreviewTests: XCTestCase {
    @MainActor func testRepeatedFullNotificationsRecheckOnceAndKeepPresentations() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        var checks = 0
        fixture.history = { [weak fixture] in
            checks += 1
            guard checks == 1, let fixture, let model = fixture.model else { return }
            let old = fixture.shell.beginWorkflow()
            model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
            model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
            XCTAssertTrue(old.permits())
            XCTAssertEqual(model.gallery?.layout?.total, 1)
        }
        let model = try await fixture.start()
        try await waitUntil { model.settled && model.gallery?.layout?.total == 1 }
        model.errorMessage = "Immich unavailable"
        let access = model.$libraryInfo.sink { XCTAssertEqual($0?.appleAccess, .full) }
        let window = model.$gallery.sink { XCTAssertEqual($0?.layout?.total, 1) }
        defer { access.cancel() }
        defer { window.cancel() }
        model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
        model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
        try await waitUntil { model.settled }
        XCTAssertEqual(model.errorMessage, "Immich unavailable")
        XCTAssertEqual(fixture.scans, 1)
        XCTAssertEqual(checks, 2)
        model.refresh()
        model.photoLibraryChanged(assetsChanged: true, authorization: .authorized)
        try await waitUntil { model.settled }
        XCTAssertEqual(checks, 4)
    }

    @MainActor func testPendingColdStartDoesNotPromptAndForegroundGrantLoadsCatalog() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start(authorization: .notDetermined, initiallyStarted: false)
        model.start()
        try await waitUntil { model.settled }
        XCTAssertEqual(fixture.scans, 1)
        XCTAssertFalse(fixture.requestedPermission)
        XCTAssertNil(model.errorMessage)
        XCTAssertTrue(model.gallery?.layout?.total == 0)
        XCTAssertFalse(ApplePhotosStore.shouldDeferScan(authorization: .denied, requestPermission: false))
        XCTAssertFalse(ApplePhotosStore.shouldDeferScan(authorization: .restricted, requestPermission: false))
        XCTAssertFalse(ApplePhotosStore.shouldDeferScan(authorization: .notDetermined, requestPermission: true))

        fixture.authorization = .authorized
        model.reconcileAppleAuthorization(.authorized)
        try await waitUntil { model.settled && (model.gallery?.layout?.total ?? 0) > 0 }
        XCTAssertEqual(fixture.scans, 2)
        XCTAssertFalse(fixture.requestedPermission)
        XCTAssertNil(model.errorMessage)
    }

    @MainActor func testInitialFullGrantDuringPermissionRequestPublishesOnceWithoutCancellation() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start(authorization: .notDetermined, initiallyStarted: false)
        model.start()
        try await waitUntil { model.settled }
        fixture.holdScan = true
        model.refresh(requestPermission: true)
        try await waitUntil { fixture.heldScan != nil }
        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.authorization = .authorized
        model.reconcileAppleAuthorization(.authorized)
        XCTAssertEqual(model.gallery?.layout?.total, 0)
        fixture.heldScan = nil
        fixture.holdScan = false
        scan.resume(returning: fixture.snapshot(.full))
        try await waitUntil { model.settled }
        XCTAssertEqual(fixture.scans, 2)
        XCTAssertEqual(model.gallery?.layout?.total, 1)
        XCTAssertNil(model.errorMessage)
    }

    @MainActor func testColdStartCountDistinguishesWaitingPreviewAndFilteredResults() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start(initiallyStarted: false)
        fixture.simulatePreview = true
        fixture.holdScan = true
        model.start()
        try await waitUntil { fixture.heldPreview != nil }
        XCTAssertTrue(model.isBusy)
        XCTAssertNil(model.galleryPhotoCount)
        let diagnostic = "Synthetic transfer failure before preview"
        model.errorMessage = diagnostic

        let preview = try XCTUnwrap(fixture.heldPreview)
        fixture.heldPreview = nil
        preview.resume()
        try await waitUntil { fixture.heldScan != nil && model.gallery?.layout?.total == 1 }
        XCTAssertEqual(model.galleryPhotoCount, "取得済みの写真・ビデオ 1 枚")
        XCTAssertEqual(model.errorMessage, diagnostic)
        XCTAssertFalse(model.canTransfer)
        _ = try await fixture.shell.ordinaryContent.validate(
            keys: [fixture.asset.key],
            context: fixture.shell.beginWorkflow()
        )

        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        fixture.holdScan = false
        scan.resume(returning: fixture.snapshot(.full))
        try await waitUntil { model.settled }
        XCTAssertEqual(model.galleryPhotoCount, "1 枚の写真・ビデオ")
        XCTAssertEqual(model.libraryInfo?.appleAccess, .full)
        XCTAssertEqual(model.errorMessage, diagnostic)

        model.browse(BrowserOptions(filter: .all, presence: .immichOnly, query: "", sort: .newest))
        try await waitUntil { model.gallery?.layout?.total == 0 }
        let unfiltered = try await model.fixtureTile()
        XCTAssertEqual(unfiltered.preview.key, fixture.asset.key)
        XCTAssertEqual(model.galleryPhotoCount, "0 枚の写真・ビデオ")
    }
}

final class ForegroundAuthorizationTests: XCTestCase {
    @MainActor func testStopDuringObserverScanDoesNotStartItsDeferredAlbumRefresh() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await waitUntil { model.settled }
        model.refreshAlbums()
        try await waitUntil { model.settled }
        let albums = fixture.albumReads

        fixture.holdScan = true
        model.photoLibraryChanged(assetsChanged: true)
        try await waitUntil { fixture.heldScan != nil }
        model.stop()
        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.holdScan = false
        fixture.heldScan = nil
        scan.resume(returning: fixture.snapshot(.full))
        try await waitUntil { model.settled }
        XCTAssertEqual(fixture.albumReads, albums)
    }

    @MainActor func testAutomaticRefreshPreservesDiagnosticAndAccessInvalidationRedactsDetail() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await waitUntil { model.settled }
        let diagnostic = "Synthetic transfer failure with original detail"
        model.errorMessage = diagnostic
        model.refreshAlbums()
        try await waitUntil { model.settled }
        XCTAssertEqual(model.errorMessage, diagnostic)
        // This generated library has no Immich connection: trash refresh fails.
        model.refreshTrash()
        try await waitUntil { model.settled }
        XCTAssertNotNil(model.view?.error)
        XCTAssertEqual(model.errorMessage, diagnostic)
        fixture.albumFailure = "Synthetic album refresh failure"
        model.refreshAlbums()
        try await waitUntil { model.settled }
        XCTAssertEqual(model.view?.error, fixture.albumFailure)
        XCTAssertEqual(model.errorMessage, diagnostic)
        fixture.albumFailure = nil
        fixture.holdScan = true
        model.refresh(preservingError: true)
        try await waitUntil { fixture.heldScan != nil }
        model.refreshAlbums()
        model.refreshTrash()
        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        fixture.holdScan = false
        scan.resume(returning: fixture.snapshot(.full))
        try await waitUntil { model.settled }
        XCTAssertEqual(model.errorMessage, diagnostic)
        model.photoLibraryChanged(assetsChanged: false)
        try await waitUntil { model.settled }
        XCTAssertEqual(model.errorMessage, diagnostic)
        let accessChanged = "写真へのアクセスが変わりました。処理結果を確認してください。"
        model.photoLibraryChanged(assetsChanged: true)
        XCTAssertEqual(model.errorMessage, accessChanged)
        try await waitUntil { model.settled }
        XCTAssertEqual(model.errorMessage, accessChanged)
        model.refreshAlbums(preservingError: false)
        try await waitUntil { model.settled }
        XCTAssertNil(model.errorMessage)
        model.errorMessage = diagnostic
        model.refreshTrash(preservingError: false)
        try await waitUntil { model.settled }
        XCTAssertEqual(model.errorMessage, model.view?.error)
        XCTAssertNotNil(model.errorMessage, "Explicit retry displays its fresh failure")
    }

    @MainActor func testAutomaticScanRedactsDiagnosticWhenCatalogAccessChanges() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await waitUntil { model.settled }
        XCTAssertEqual(model.libraryInfo?.appleAccess, .full)
        model.errorMessage = "Synthetic transfer failure with original detail"
        fixture.holdScan = true
        model.refresh(preservingError: true)
        try await waitUntil { fixture.heldScan != nil }
        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        fixture.holdScan = false
        scan.resume(returning: fixture.snapshot(.limited))
        try await waitUntil { model.settled }
        XCTAssertEqual(model.libraryInfo?.appleAccess, .limited)
        XCTAssertEqual(model.errorMessage, "写真へのアクセスが変わりました。処理結果を確認してください。")
    }

    @MainActor func testLimitedForegroundBeforeStartCannotOvertakePersistedInitialization() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start(authorization: .limited, access: .limited, initiallyStarted: false)
        var notifications = 0
        model.beforeAppleChange = { notifications += 1 }
        fixture.holdScan = true
        model.reconcileAppleAuthorization(.limited)
        // Allow a prestart notification to reach its first scan.
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertFalse(model.started)
        XCTAssertNil(model.work)
        XCTAssertEqual(notifications, 0)
        XCTAssertEqual(fixture.stateReads, 0)
        XCTAssertEqual(fixture.scans, 0)

        model.beforeAppleChange = nil
        model.photoLibraryChanged(assetsChanged: true, authorization: .limited)
        model.start()
        try await waitUntil { fixture.heldScan != nil }
        XCTAssertTrue(model.started)
        XCTAssertEqual(fixture.stateReads, 1, "Production start must load the saved state exactly once")
        XCTAssertEqual(
            model.view?.appleScope,
            "foreground-generated",
            "Persisted scope must beat the new random start scope"
        )
        XCTAssertEqual(fixture.scans, 1, "The first native scan follows persisted initialization")
        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        scan.resume(returning: fixture.snapshot(.limited))
        try await waitUntil { !model.isBusy && (model.gallery?.layout?.total ?? 0) > 0 }
        XCTAssertTrue(model.libraryReady)
        XCTAssertEqual(fixture.stateReads, 1)
        let photo = try await model.loadFixturePhoto()
        XCTAssertEqual(photo.assets.map(\.key), [fixture.asset.key])
        XCTAssertFalse(fixture.requestedPermission)
    }

    @MainActor func testUnchangedLimitedForegroundWithoutObserverRequiresFreshSurvivingRoster() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        var survivor = fixture.asset
        survivor.key = AssetKey(provider: .apple, scope: "foreground-generated", assetID: "survivor")
        survivor.name = "survivor.JPG"
        survivor.revision = "survivor-1"
        survivor.resources[0].sha1 = String(repeating: "2", count: 40)
        fixture.initialAssets = [fixture.asset, survivor]
        let model = try await fixture.start(authorization: .limited, access: .limited)
        try await waitUntil { !model.isBusy && model.gallery?.layout?.total == 2 }
        let oldContext = fixture.shell.beginWorkflow()
        _ = try await fixture.shell.ordinaryContent.validate(keys: [fixture.asset.key], context: oldContext)
        let cacheKey = NSString(string: "generated-limited-cache")
        let raster = PlatformImage()
        model.thumbnails.setObject(raster, forKey: cacheKey)
        model.previews.setObject(raster, forKey: cacheKey)
        let generation = model.thumbnailGeneration
        let previousScans = fixture.scans
        fixture.holdScan = true

        // Limited membership changed without a PHChange or an authorization transition.
        model.reconcileAppleAuthorization(.limited)
        let handoffContext = fixture.shell.beginWorkflow()
        XCTAssertFalse(oldContext.permits())
        XCTAssertFalse(handoffContext.permits())
        XCTAssertNotEqual(model.thumbnailGeneration, generation)
        XCTAssertNil(model.thumbnails.object(forKey: cacheKey))
        XCTAssertNil(model.previews.object(forKey: cacheKey))
        try await waitUntil { fixture.heldScan != nil }
        await assertDenied(fixture, key: fixture.asset.key)
        await assertDenied(fixture, key: survivor.key)
        let scan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        scan.resume(returning: LibrarySnapshot(
            provider: .apple, scope: "foreground-generated", assets: [survivor], access: .limited
        ))
        try await waitUntil { !model.isBusy }
        await assertDenied(fixture, key: fixture.asset.key)
        _ = try await fixture.shell.ordinaryContent.validate(
            keys: [survivor.key], context: fixture.shell.beginWorkflow()
        )
        let photo = try await model.loadFixturePhoto()
        XCTAssertEqual(photo.assets.map(\.key), [survivor.key])
        XCTAssertEqual(fixture.scans, previousScans + 1)
        XCTAssertFalse(oldContext.permits())
        XCTAssertFalse(handoffContext.permits())
        XCTAssertFalse(fixture.requestedPermission)
        XCTAssertFalse(model.canTransfer)
    }

    @MainActor func testSelectionQueueSettlesAfterSuccessFailureAndRapidClicks() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await waitUntil { !model.isBusy && (model.gallery?.layout?.total ?? 0) > 0 }
        let photo = try await model.fixtureTile()
        model.select(photo, selected: true)
        model.select(photo, selected: false)
        model.select(photo, selected: true)
        XCTAssertTrue(model.gallerySelectionPending)
        try await waitUntil { !model.gallerySelectionPending }
        let selected = try await model.fixtureTile()
        XCTAssertTrue(selected.selected)
        XCTAssertEqual(selected.preview.key, fixture.asset.key)
        model.clearGallerySelection()
        try await waitUntil { !model.gallerySelectionPending }
        let empty = try await fixture.runtime.query.selectionSummary()
        XCTAssertEqual(empty.assets, 0)

        var calls = 0
        model.beforeGallerySelection = {
            calls += 1
            XCTAssertTrue(model.gallerySelectionPending, "An earlier failed command cannot clear a later pending click")
            if calls == 1 {
                throw SuwopError("Synthetic selection command failure")
            }
        }
        model.select(photo, selected: true)
        model.select(photo, selected: true)
        XCTAssertTrue(model.gallerySelectionPending)
        try await waitUntil { !model.gallerySelectionPending }
        XCTAssertEqual(calls, 2)
        let retried = try await model.fixtureTile()
        XCTAssertTrue(retried.selected)
        XCTAssertEqual(retried.preview.key, fixture.asset.key)
        XCTAssertNotNil(model.errorMessage)
        model.beforeGallerySelection = nil
        model.clearGallerySelection()
        try await waitUntil { !model.gallerySelectionPending }
        let cleared = try await fixture.runtime.query.selectionSummary()
        XCTAssertEqual(cleared.assets, 0)
    }

    @MainActor func testFailedNotificationRetriesOnSameAuthorizationAndMembershipChangeAlsoSuspendsAdmission(
    ) async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await waitUntil { !model.isBusy && (model.gallery?.layout?.total ?? 0) > 0 }
        fixture.holdScan = true
        model.beforeAppleChange = { throw SuwopError("Synthetic failed invalidation delivery") }
        model.reconcileAppleAuthorization(.limited)
        let failedContext = fixture.shell.beginWorkflow()
        try await waitUntil { model.errorMessage != nil }
        XCTAssertFalse(failedContext.permits())
        XCTAssertFalse(fixture.shell.beginWorkflow().permits())
        model.beforeAppleChange = nil
        model.reconcileAppleAuthorization(.limited)
        try await waitUntil { fixture.heldScan != nil }
        await assertDenied(fixture, key: fixture.asset.key)
        let retryScan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        retryScan.resume(returning: fixture.snapshot(.limited))
        try await waitUntil { !model.isBusy }
        _ = try await fixture.shell.ordinaryContent.validate(
            keys: [fixture.asset.key],
            context: fixture.shell.beginWorkflow()
        )
        XCTAssertFalse(failedContext.permits())

        // Same-status Limited membership removal must close admission synchronously.
        model.photoLibraryChanged(assetsChanged: true)
        let membershipHandoff = fixture.shell.beginWorkflow()
        XCTAssertFalse(membershipHandoff.permits())
        try await waitUntil { fixture.heldScan != nil }
        await assertDenied(fixture, key: fixture.asset.key)
        let membershipScan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        membershipScan.resume(returning: LibrarySnapshot(
            provider: .apple,
            scope: "foreground-generated",
            assets: [],
            access: .limited
        ))
        try await waitUntil { !model.isBusy }
        await assertDenied(fixture, key: fixture.asset.key)
        XCTAssertFalse(membershipHandoff.permits())
    }

    @MainActor func testForegroundRevocationAndRegrantRequireFreshScanWithoutRevivingOldContexts() async throws {
        let fixture = try ForegroundAuthorizationFixture()
        defer { try? FileManager.default.removeItem(at: fixture.root) }
        let model = try await fixture.start()
        try await waitUntil { !model.isBusy && (model.gallery?.layout?.total ?? 0) > 0 }
        let key = fixture.asset.key
        let oldContext = fixture.shell.beginWorkflow()
        let generation = model.thumbnailGeneration
        let initialScans = fixture.scans
        model.reconcileAppleAuthorization(.authorized)
        XCTAssertEqual(model.thumbnailGeneration, generation, "Unchanged foreground permission must not rescan")
        XCTAssertEqual(fixture.scans, initialScans)

        fixture.holdScan = true
        model.reconcileAppleAuthorization(.denied)
        let duringHandoff = fixture.shell.beginWorkflow()
        XCTAssertFalse(oldContext.permits())
        XCTAssertFalse(duringHandoff.permits(), "New native work must be blocked before Rust consumes AppleChanged")
        XCTAssertNotEqual(model.thumbnailGeneration, generation)
        try await waitUntil { fixture.heldScan != nil }
        await assertDenied(fixture, key: key)
        XCTAssertFalse(duringHandoff.permits(), "A context created inside the handoff must never revive")
        let deniedScan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        deniedScan.resume(throwing: SuwopError("Synthetic permission denied"))
        try await waitUntil { !model.isBusy }
        await assertDenied(fixture, key: key)

        model.reconcileAppleAuthorization(.limited)
        let regrantHandoff = fixture.shell.beginWorkflow()
        XCTAssertFalse(regrantHandoff.permits())
        try await waitUntil { fixture.heldScan != nil }
        await assertDenied(fixture, key: key)
        let limitedScan = try XCTUnwrap(fixture.heldScan)
        fixture.heldScan = nil
        limitedScan.resume(returning: fixture.snapshot(.limited))
        try await waitUntil { !model.isBusy }
        _ = try await fixture.shell.ordinaryContent.validate(keys: [key], context: fixture.shell.beginWorkflow())
        XCTAssertFalse(oldContext.permits())
        XCTAssertFalse(duringHandoff.permits())
        XCTAssertFalse(regrantHandoff.permits())
        XCTAssertFalse(fixture.requestedPermission, "Foreground refresh must not prompt for permission")
        XCTAssertFalse(model.canTransfer, "A fresh Limited scan cannot enable transfer")
    }

    @MainActor private func assertDenied(_ fixture: ForegroundAuthorizationFixture, key: AssetKey) async {
        do {
            _ = try await fixture.shell.ordinaryContent.validate(keys: [key], context: fixture.shell.beginWorkflow())
            XCTFail("Stale Apple content authority survived before a fresh scan completed")
        } catch {}
    }
}

@MainActor private func waitUntil(_ condition: () -> Bool) async throws {
    for _ in 0 ..< 300 {
        if condition() {
            return
        }
        try await Task.sleep(for: .milliseconds(10))
    }
    throw SuwopError("Foreground authorization scenario did not settle")
}
