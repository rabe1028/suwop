import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

final class VisualRegressionTests: XCTestCase {
    @MainActor func testScreens() async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        XCTAssertEqual(scene.screen.bounds.size, CGSize(width: 402, height: 874))
        XCTAssertEqual(scene.screen.scale, 3)
        XCTAssertEqual(Locale.current.identifier, "ja_JP")
        XCTAssertEqual(TimeZone.current.secondsFromGMT(), 0)
        UIView.setAnimationsEnabled(false)
        defer { UIView.setAnimationsEnabled(true) }
        UserDefaults.standard.set(3, forKey: "galleryDensity")
        let empty = try SnapshotFixtures.model(populated: false)
        let model = try SnapshotFixtures.model()
        try await capture("gallery-empty", view: GalleryView(model: empty))
        try await capture("gallery-empty-dark", view: GalleryView(model: empty), dark: true)
        try await capture("gallery-empty-large-text", view: GalleryView(model: empty), largeText: true)
        try await capturePopulatedGallery(model: model)
        let photo = try await model.loadFixturePhoto(.init(provider: .apple, scope: "vrt", assetID: "photo-0"))
        let key = try XCTUnwrap(photo.assets.first?.key)
        try await captureViewers(model: model, key: key)
        try await capture("photo-info", view: PhotoInfo(photo: photo, model: model))
        let cached = try SnapshotLibraryFixture.model(cachedAlbums: true)
        let unverified = try await firstAlbum(cached)
        XCTAssertEqual(unverified.visibleCount, 0)
        XCTAssertFalse(unverified.fullAccess)
        let verified = try await firstAlbum(model)
        XCTAssertEqual(verified.visibleCount, 6)
        XCTAssertTrue(verified.fullAccess)
        try await capture("albums", view: NavigationStack { AlbumsScreen(model: cached) })
        try await capture("connection", view: ConnectionView(model: empty))
        try await capture("transfers", view: TransfersView(model: empty))
        try await capture("trash-empty", view: TrashView(model: empty))
        try await capture("trash-cached", view: TrashView(model: SnapshotFixtures.trashModel(pending: false)))
        try await capture("trash-pending", view: TrashView(model: SnapshotFixtures.trashModel(pending: true)))
        try await capture("apple-trash-guidance", view: AppleTrashView(model: empty))
        try await capture("apple-trash-pending", view: AppleTrashView(model: SnapshotFixtures.appleTrashModel()))
        try await captureAppleVisibility()
        try await captureProtectedPhotos()
        try await captureImmichLocked()
        try await capture(
            "apple-trash-pending-large-text",
            view: AppleTrashView(model: SnapshotFixtures.appleTrashModel()),
            largeText: true,
            scrollToBottom: true
        )
        let editor = try await SnapshotFixtures.editor()
        try await capture("editor", view: ImageEditorView(model: editor, finish: { _ in }), dark: true)
        try await capture(
            "editor-large-text",
            view: ImageEditorView(model: editor, finish: { _ in }),
            dark: true,
            largeText: true
        )
        try await capture(
            "editor-large-text-bottom",
            view: ImageEditorView(model: editor, finish: { _ in }),
            dark: true,
            largeText: true,
            scrollToBottom: true
        )
        try await SnapshotFixtures.closeEditor(editor)
        let adjusted = try await SnapshotFixtures.editor(adjusted: true)
        try await capture("editor-adjusted", view: ImageEditorView(model: adjusted, finish: { _ in }), dark: true)
        try await SnapshotFixtures.closeEditor(adjusted)
        let copy = PhotoEditCopyView(targets: model.editingTargets(photo), finish: { _, _ in })
        try await capture("edit-copy", view: copy)
        try await capture("edit-copy-dark", view: copy, dark: true)
        try await capture("edit-copy-large-text", view: copy, largeText: true)
        let clipboard = try await SnapshotFixtures.editClipboardModel()
        try await capture("edit-paste-pending", view: EditPasteRecordsView(model: clipboard))
        try await capture(
            "edit-paste-pending-large-text",
            view: EditPasteRecordsView(model: clipboard),
            largeText: true
        )
    }

    @MainActor private func firstAlbum(_ model: LibraryModel) async throws -> AlbumSummary {
        let query = try XCTUnwrap(model.query)
        let albums = try await query.albums(.init(limit: 1))
        return try XCTUnwrap(albums.first)
    }

    @MainActor private func capturePopulatedGallery(model: LibraryModel) async throws {
        try await capture("gallery", view: GalleryView(model: model), waitForThumbnails: true)
        try await capture("gallery-dark", view: GalleryView(model: model), dark: true, waitForThumbnails: true)
        let selected = try await model.fixtureTile()
        let selectionModel = try SnapshotFixtures.model(selectedPhotoIDs: [selected.id])
        selectionModel.openGallery(.days)
        await selectionModel.opening?.value
        let window = try XCTUnwrap(selectionModel.gallery)
        let selection = NavigationStack {
            WindowedPhotoGrid(model: selectionModel, window: window, selecting: true, tap: { _ in })
                .navigationTitle("写真を選択")
        }
        try await capture("selection", view: selection, waitForThumbnails: true)
    }

    @MainActor func testSemanticSearch() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let store = try LocalStore(root: root)
        // Snapshot an inference-capable device; the simulator has no Neural Engine.
        let search = SemanticSearchModel(store: store, prepareModel: { _ in }, image: { _ in
            throw SuwopError("This fixture must never request image inference")
        })
        let library = try SnapshotFixtures.model()
        search.library = library
        try await capture("semantic-search", view: NavigationStack { ContentAnalysisView(semantic: search) })
        let configured = try await store.configureInference(dimensions: 256, budget: 1536 << 20)
        try await store.pauseInference(key: configured.modelKey)
        await search.restore()
        XCTAssertEqual(search.inference?.state, "paused")
        XCTAssertFalse(search.busy)
        search.dimensions = 512
        await search.selectDimensions()
        XCTAssertNil(search.status)
        search.dimensions = 256
        await search.selectDimensions()
        XCTAssertEqual(search.inference?.state, "paused")
        try await capture(
            "semantic-search-paused-large-text",
            view: NavigationStack { ContentAnalysisView(semantic: search) },
            largeText: true,
            scrollToBottom: true
        )
    }

    @MainActor func testViewerProcessingScreens() async throws {
        UIView.setAnimationsEnabled(false)
        defer { UIView.setAnimationsEnabled(true) }
        let model = try SnapshotLibraryFixture.model()
        let first = try await model.fixtureTile()
        XCTAssertEqual(first.preview.key.assetID, "photo-5")
        for variant in ViewerProgressPreview.allCases {
            try await capture(variant.rawValue, view: variant.makeView(), largeText: variant.largeText)
        }
    }

    @MainActor private func captureImmichLocked() async throws {
        for name in ["immich-locked-form", "immich-locked-open", "immich-locked-preview", "immich-locked-large-text"] {
            let fixture = try ImmichLockedPhotoFixture(protectedSource: true)
            let model = try await fixture.start()
            if name != "immich-locked-form" {
                try await fixture.open()
            }
            if name == "immich-locked-preview" {
                model.immichLocked.requestImage(
                    entryID: ImmichLockedFixtureData.firstID,
                    sceneID: ImmichLockedFixtureData.sceneID
                )
                try await fixture.settle { model.immichLocked.view(for: ImmichLockedFixtureData.sceneID)?.image != nil }
            }
            try await capture(
                name,
                view: ImmichLockedPhotosView(session: model.immichLocked, sceneID: ImmichLockedFixtureData.sceneID),
                largeText: name.hasSuffix("large-text")
            )
            model.immichLocked.close()
            fixture.releaseHeld()
        }
    }

    @MainActor private func captureProtectedPhotos() async throws {
        // Each mounted screen owns its actual authorization session. Delayed
        // SwiftUI disappearance from one capture cannot close the next grant.
        for name in ["protected-photos-locked", "protected-photos-open", "protected-photos-open-large-text"] {
            let fixture = try ProtectedPhotoFixture()
            let model = try await fixture.start()
            if name != "protected-photos-locked" {
                try await fixture.open()
            }
            try await capture(
                name,
                view: ProtectedPhotosView(session: model.protection, sceneID: ProtectedPhotoFixture.sceneID),
                largeText: name.hasSuffix("large-text")
            )
            model.protection.close()
        }
    }

    @MainActor private func captureAppleVisibility() async throws {
        try await capture(
            "apple-visibility-unknown",
            view: AppleVisibilityView(model: SnapshotFixtures.appleVisibilityModel())
        )
        try await capture(
            "apple-visibility-observed-large-text",
            view: AppleVisibilityView(model: SnapshotFixtures.appleVisibilityModel(observed: true)),
            largeText: true,
            scrollToBottom: true
        )
    }

    @MainActor private func captureViewers(model: LibraryModel, key: AssetKey) async throws {
        try await capture("viewer", view: PhotoViewer(model: model, key: key), dark: true)
        let videoFixture = try ImmichArchivePhotoFixture(video: true)
        let videoModel = try await videoFixture.start()
        defer {
            videoModel.immichArchive.close(sceneID: ImmichArchivePhotoFixture.sceneID)
            videoFixture.releaseHeld()
        }
        let video = try await videoModel.loadFixturePhoto()
        let videoKey = try XCTUnwrap(video.assets.first?.key)
        try await capture("viewer-video", view: PhotoViewer(model: videoModel, key: videoKey), dark: true)
    }

    @MainActor private func capture(
        _ name: String,
        view: some View,
        dark: Bool = false,
        largeText: Bool = false,
        scrollToBottom: Bool = false,
        waitForThumbnails: Bool = false
    ) async throws {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.first as? UIWindowScene)
        let sceneTraits = SceneCaptureTraits(
            scene: scene, category: largeText ? .accessibilityExtraLarge : .large
        )
        defer { sceneTraits.restore() }
        let raster = RasterMountObservation()
        let mount = SnapshotMount()
        let root = view
            .environment(\.immichLockedRasterGeometry) { frame in raster.frame = frame }
            .environment(\.vrtThumbnailObservation) { event in
                mount.observeThumbnail(event)
            }
            .fixedPlaces()
            .environment(\.colorScheme, dark ? .dark : .light)
            .preferredColorScheme(dark ? .dark : .light)
            .environment(\.locale, Locale(identifier: "ja_JP"))
            .environment(\.timeZone, TimeZone(secondsFromGMT: 0) ?? .gmt)
            .environment(\.calendar, Calendar(identifier: .gregorian))
            .environment(\.dynamicTypeSize, largeText ? .accessibility3 : .large)
            .onAppear { mount.appeared = true }
        let controller = UIHostingController(rootView: root)
        controller.overrideUserInterfaceStyle = dark ? .dark : .light
        let window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        window.overrideUserInterfaceStyle = dark ? .dark : .light
        window.traitOverrides.preferredContentSizeCategory = largeText ? .accessibilityExtraLarge : .large
        window.rootViewController = controller
        window.makeKeyAndVisible()
        defer { window.isHidden = true
            window.rootViewController = nil
        }
        try await waitForSnapshotMount(
            name, window: window, mount: mount, waitForThumbnails: waitForThumbnails, scrollToBottom: scrollToBottom
        )
        if name == "viewer" || name.hasPrefix("viewer-") {
            // The viewer has its own asynchronous media loading path.
            try await Task.sleep(for: .milliseconds(600))
            controller.view.layoutIfNeeded()
        }
        if scrollToBottom {
            try await scrollToEnd(of: controller.view)
        }
        if name == "immich-locked-preview" {
            for _ in 0 ..< 200 {
                if raster.isVisible(in: window) {
                    break
                }
                try await Task.sleep(for: .milliseconds(10))
                controller.view.layoutIfNeeded()
            }
            guard raster.isVisible(in: window) else {
                try SnapshotComparison.diagnostic(render(window), named: name + "-readiness-timeout")
                XCTFail("Mounted Image branch must have visible geometry before capture")
                throw SuwopError("Mounted Image branch did not report visible geometry")
            }
        }
        try await SnapshotComparison.verify(
            named: name,
            afterSettling: {
                if waitForThumbnails {
                    let readiness = mount.thumbnailReadiness(in: window.bounds)
                    guard readiness.visible, readiness.missing.isEmpty else {
                        throw SuwopError("\(name): visible thumbnails were not ready: \(readiness.missing)")
                    }
                }
                if scrollToBottom {
                    let scroll = try XCTUnwrap(scrollView(in: controller.view))
                    guard abs(scroll.contentOffset.y - bottomOffset(for: scroll)) < 1 else {
                        throw SuwopError("\(name): scroll view moved before capture")
                    }
                }
                try requireCaptureTraits(window: window, controller: controller, name: name, largeText: largeText)
            },
            render: { render(window) }
        )
    }

    @MainActor private func waitForSnapshotMount(
        _ name: String,
        window: UIWindow,
        mount: SnapshotMount,
        waitForThumbnails: Bool,
        scrollToBottom: Bool
    ) async throws {
        let controller = try XCTUnwrap(window.rootViewController)
        do {
            try await mount.wait(for: controller) {
                if waitForThumbnails {
                    let readiness = mount.thumbnailReadiness(in: window.bounds)
                    guard readiness.visible, readiness.missing.isEmpty else { return false }
                }
                return captureLayoutReady(name, in: controller.view, scrollToBottom: scrollToBottom)
            }
        } catch SnapshotMount.MountError.timedOut {
            try SnapshotComparison.diagnostic(render(window), named: name + "-mount-timeout")
            let readiness = mount.thumbnailReadiness(in: window.bounds)
            throw SuwopError(
                "\(name): snapshot mount timed out; visible tiles: \(readiness.visible), missing thumbnails: \(readiness.missing)"
            )
        }
    }
}

extension VisualRegressionTests {
    @MainActor private func scrollToEnd(of view: UIView) async throws {
        let scroll = try XCTUnwrap(scrollView(in: view))
        XCTAssertGreaterThan(scroll.contentSize.height, scroll.bounds.height)
        // Scroll views can resize after the first layout, and List also measures cells lazily.
        for _ in 0 ..< 20 {
            let bottom = bottomOffset(for: scroll)
            scroll.setContentOffset(CGPoint(x: 0, y: bottom), animated: false)
            try await Task.sleep(for: .milliseconds(100))
            view.layoutIfNeeded()
            guard isSettledAtBottom(scroll, offset: bottom) else { continue }
            if scroll is UICollectionView {
                // Navigation Liquid Glass updates after List scrolling ends.
                try await Task.sleep(for: .milliseconds(800))
                view.layoutIfNeeded()
                guard isSettledAtBottom(scroll, offset: bottom) else { continue }
            }
            return
        }
        throw SuwopError("Snapshot scroll view did not settle at the bottom")
    }

    @MainActor private func bottomOffset(for scroll: UIScrollView) -> CGFloat {
        let contentBottom = scroll.contentSize.height - scroll.bounds.height
        return scroll is UICollectionView ? contentBottom + scroll.adjustedContentInset.bottom : contentBottom
    }

    @MainActor private func isSettledAtBottom(_ scroll: UIScrollView, offset: CGFloat) -> Bool {
        abs(bottomOffset(for: scroll) - offset) < 1 && abs(scroll.contentOffset.y - offset) < 1
    }

    @MainActor private func captureLayoutReady(_ name: String, in view: UIView, scrollToBottom: Bool) -> Bool {
        if name == "immich-locked-large-text", navigationBars(in: view).isEmpty {
            return false
        }
        guard scrollToBottom else { return true }
        guard let scroll = scrollView(in: view) else { return false }
        return scroll.contentSize.height > scroll.bounds.height
    }

    @MainActor private func requireCaptureTraits(
        window: UIWindow, controller: UIViewController, name: String, largeText: Bool
    ) throws {
        let expected: UIContentSizeCategory = largeText ? .accessibilityExtraLarge : .large
        let bars = navigationBars(in: controller.view)
        let observed = [
            window.traitCollection.preferredContentSizeCategory,
            controller.traitCollection.preferredContentSizeCategory,
            controller.view.traitCollection.preferredContentSizeCategory,
        ] + bars.map(\.traitCollection.preferredContentSizeCategory)
        guard observed.allSatisfy({ $0 == expected }) else {
            throw SuwopError("\(name): expected text size \(expected.rawValue), observed \(observed.map(\.rawValue))")
        }
        if name == "immich-locked-large-text", bars.isEmpty {
            throw SuwopError("The large-text toolbar must be observed for its native trait assertion")
        }
    }

    @MainActor private func navigationBars(in view: UIView) -> [UINavigationBar] {
        if let bar = view as? UINavigationBar {
            return [bar]
        }
        return view.subviews.flatMap { navigationBars(in: $0) }
    }

    @MainActor private func render(_ window: UIWindow) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 3
        format.opaque = true
        return UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { _ in
            XCTAssertTrue(window.drawHierarchy(in: window.bounds, afterScreenUpdates: true))
        }
    }

    @MainActor private final class RasterMountObservation {
        var frame = CGRect.zero

        func isVisible(in window: UIWindow) -> Bool {
            !frame.isEmpty && frame.intersects(window.frame)
        }
    }

    @MainActor private func scrollView(in view: UIView) -> UIScrollView? {
        if let scroll = view as? UIScrollView {
            return scroll
        }
        return view.subviews.compactMap { scrollView(in: $0) }.first
    }
}
