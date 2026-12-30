import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

@MainActor final class ViewerSheetTests: XCTestCase {
    private struct Viewer: View {
        @ObservedObject var model: LibraryModel
        let photos: ViewerPhotos
        @State var sheet: ViewerSheet?

        var body: some View {
            Color.black
                .sheet(item: $sheet) {
                    ViewerSheetContent(
                        model: model,
                        sheet: $0,
                        photo: photos.photo(in: model),
                        photos: photos,
                        sceneID: "test",
                        afterwards: { $0() }
                    )
                }
                .keepsUp(photos, with: model)
        }
    }

    private var window: UIWindow?

    override func tearDown() async throws {
        window?.isHidden = true
        window = nil
    }

    func testInformationStaysWithItsPhotoAndLeavesTogetherWithIt() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let photos = try await ViewerPhotos(ViewerRequest(library.tile(1)))
        await photos.open(library.model)
        await photos.describe(in: library.model)
        let sheet = try ViewerSheet.information(XCTUnwrap(photos.photo(in: library.model)))
        let root = try present(Viewer(model: library.model, photos: photos, sheet: sheet))
        try await eventually { root.presentedViewController != nil }

        library.model.details.withdraw()
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertNotNil(root.presentedViewController, "An access change leaves the sheet and its close button")

        try await library.contain([0, 2])
        try await eventually { photos.shown?.preview.key == DatedLibrary.key(2) }
        try await eventually({ root.presentedViewController == nil }, "The sheet must not show another photo")
    }

    func testInformationOfTheOnlyPhotoLeavesWithIt() async throws {
        let library = try await DatedLibrary([0])
        let photos = try await ViewerPhotos(ViewerRequest(library.tile(0)))
        await photos.open(library.model)
        await photos.describe(in: library.model)
        let sheet = try ViewerSheet.information(XCTUnwrap(photos.photo(in: library.model)))
        let root = try present(Viewer(model: library.model, photos: photos, sheet: sheet))
        try await eventually { root.presentedViewController != nil }
        try await library.contain([])
        try await eventually { photos.missing }
        try await eventually { root.presentedViewController == nil }
    }

    func testEditsNeverMoveOnToTheNextPhoto() async throws {
        let sheets: [(UnifiedPhoto) -> ViewerSheet] = [
            { .copyEdits($0) }, { .edit($0, reverting: false) }, { .edit($0, reverting: true) },
        ]
        for sheet in sheets {
            let library = try await DatedLibrary([0, 1, 2])
            let photos = try await ViewerPhotos(ViewerRequest(library.tile(1)))
            await photos.open(library.model)
            await photos.describe(in: library.model)
            let opened = try sheet(XCTUnwrap(photos.photo(in: library.model)))
            let root = try present(Viewer(model: library.model, photos: photos, sheet: opened))
            try await eventually { root.presentedViewController != nil }
            try await library.contain([0, 2])
            try await eventually { photos.shown?.preview.key == DatedLibrary.key(2) }
            try await eventually({ root.presentedViewController == nil }, opened.id)
        }
    }

    /// The library is read again 80 ms after it changed, which here is while the viewer finds its place.
    func testAPhotoRemovedWhileTheViewerOpensGivesWay() async throws {
        for delay in (0 ..< 36).map({ 52 + $0 % 12 }) {
            let library = try await DatedLibrary([0, 1, 2])
            let photos = try await ViewerPhotos(ViewerRequest(library.tile(1)))
            await photos.open(library.model)
            try await Task.sleep(for: .milliseconds(delay))
            _ = try present(Viewer(model: library.model, photos: photos))
            while photos.index == nil {
                try await Task.sleep(for: .milliseconds(1))
            }
            try await library.contain([0, 2])
            try await eventually({ photos.shown?.preview.key == DatedLibrary.key(2) }, "after \(delay) ms")
            try await eventually({ photos.neighbours.previous != nil }, "after \(delay) ms")
            window?.isHidden = true
        }
    }

    private func present(_ view: some View) throws -> UIViewController {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let root = UIHostingController(rootView: view)
        window.rootViewController = root
        window.makeKeyAndVisible()
        self.window = window
        return root
    }
}
