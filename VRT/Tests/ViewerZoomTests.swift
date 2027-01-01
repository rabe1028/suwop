import AppKit
import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

@MainActor final class ViewerZoomTests: XCTestCase {
    private var reports: [Bool] = []
    private var taps = 0
    private var window: OffscreenWindow?

    override func tearDown() async throws {
        window?.close()
        window = nil
    }

    func testAPictureThatGoesAwayWhileEnlargedIsNoLongerEnlarged() async throws {
        let library = try await library()
        _ = try await open(library)
        try await enlarge()
        library.model.fetchThumbnail = { _, _, _, _ in throw SuwopError("offline") }
        library.model.invalidateThumbnails()
        try await eventually { self.reports == [true, false] }

        library.model.fetchThumbnail = { _, _, _, _ in Self.picture }
        library.model.invalidateThumbnails()
        try await enlarge()
        XCTAssertEqual(reports, [true, false, true])
    }

    func testAPageWithoutAPictureCanBeTapped() async throws {
        let library = try await library()
        library.model.fetchThumbnail = { _, _, _, _ in
            try await Task.sleep(for: .seconds(60))
            return Self.picture
        }
        _ = try await open(library)
        try await tap()

        library.model.fetchThumbnail = { _, _, _, _ in throw SuwopError("offline") }
        library.model.invalidateThumbnails()
        try await tap()
        XCTAssertEqual(reports, [])
    }

    func testThePageThatWasLeftSaysNothingAboutTheNextOne() async throws {
        let library = try await library()
        let photos = try await open(library)
        try await enlarge()
        photos.show(1)
        library.model.fetchThumbnail = { _, _, _, _ in throw SuwopError("offline") }
        library.model.invalidateThumbnails()
        try await tap()
        XCTAssertEqual(reports, [true])
    }

    func testAMovingPictureIsEnlargedByADoubleClickAndMovesWhileItIsHeld() async throws {
        var presses: [Bool] = []
        window = OffscreenWindow(ZoomableImage(
            image: Self.picture,
            label: "",
            identifier: "",
            tapped: { self.taps += 1 },
            zoomed: { self.reports.append($0) },
            pressed: { presses.append($0) }
        ))
        try await tap()
        try await enlarge()
        XCTAssertEqual(presses, [])

        try window?.send(.leftMouseDown, at: CGPoint(x: 150, y: 10))
        try await eventually { presses == [true] }
        try window?.send(.leftMouseUp, at: CGPoint(x: 150, y: 10))
        try await eventually { presses == [true, false] }

        try window?.send(.leftMouseDown, at: CGPoint(x: 150, y: 10))
        try window?.send(.leftMouseDragged, at: CGPoint(x: 150, y: 40))
        try await Task.sleep(for: .milliseconds(500))
        try window?.send(.leftMouseUp, at: CGPoint(x: 150, y: 40))
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(presses, [true, false], "A drag moves the enlarged picture")
    }

    private func library() async throws -> DatedLibrary {
        let library = try await DatedLibrary([0, 1])
        library.model.fetchThumbnail = { _, _, _, _ in Self.picture }
        return library
    }

    private func open(_ library: DatedLibrary) async throws -> ViewerPhotos {
        let tiles = try await [library.tile(0), library.tile(1)]
        let photos = ViewerPhotos(ViewerRequest(tiles[0], source: .listed(tiles)))
        window = OffscreenWindow(ViewerPhotoPage(
            model: library.model,
            photos: photos,
            tile: tiles[0],
            sceneID: "test",
            tapped: { self.taps += 1 },
            zoomed: { self.reports.append($0) },
            liveText: LiveText(),
            playback: PagePlayback(library.model),
            showsControls: true
        ))
        return photos
    }

    private func enlarge() async throws {
        let before = reports.count
        for _ in 0 ..< 20 where reports.count == before {
            try click(2)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTAssertEqual(reports.last, true)
    }

    private func tap() async throws {
        let before = taps
        for _ in 0 ..< 20 where taps == before {
            try click(1)
            try await Task.sleep(for: .milliseconds(500))
        }
        XCTAssertGreaterThan(taps, before)
    }

    private func click(_ times: Int) throws {
        for count in 1 ... times {
            try window?.send(.leftMouseDown, at: CGPoint(x: 150, y: 10), count: count)
            try window?.send(.leftMouseUp, at: CGPoint(x: 150, y: 10), count: count)
        }
    }

    private static let picture = NSImage(size: CGSize(width: 40, height: 40), flipped: false) { frame in
        NSColor.gray.setFill()
        frame.fill()
        return true
    }
}
