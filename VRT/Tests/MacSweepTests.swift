import AppKit
import Observation
import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

@Observable @MainActor private final class GridStage {
    var selecting = true
    var opened: [Int64] = []
    var swept = 0
}

private struct StagedGrid: View {
    let stage: GridStage
    let model: LibraryModel
    let window: PhotoWindow
    var records = false

    var body: some View {
        WindowedPhotoGrid(
            model: model,
            window: window,
            selecting: stage.selecting,
            selected: records ? { _ in false } : nil,
            select: records ? { tiles, _ in stage.swept += tiles.count } : nil,
            beginSelection: { stage.selecting = true },
            tap: { tile in
                if stage.selecting {
                    model.select(tile, selected: !tile.selected)
                } else {
                    stage.opened.append(tile.id)
                }
            }
        )
    }
}

/// Three photos of about 99 points stand in a row. A day of one photo leaves the rest of its row empty.
@MainActor final class MacSweepTests: XCTestCase {
    private var window: OffscreenWindow?

    override func tearDown() async throws {
        window?.close()
        window = nil
    }

    func testADragThatBeginsOnAPhotoSelectsWhileItMoves() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        _ = try await open(library)
        try await drag(CGPoint(x: 50, y: 50), CGPoint(x: 60, y: 50), CGPoint(x: 150, y: 50), CGPoint(x: 250, y: 150))
        try await eventually { library.model.selection.photos == 6 }
        try window?.send(.leftMouseUp, at: CGPoint(x: 250, y: 150))
        try await Task.sleep(for: .milliseconds(200))
        XCTAssertEqual(library.model.selection.photos, 6)
    }

    func testADragThatBeginsBesideAPhotoSelectsWhileItMoves() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        _ = try await open(library, by: .days)
        try await drag(CGPoint(x: 200, y: 100), CGPoint(x: 120, y: 110), CGPoint(x: 40, y: 120), CGPoint(x: 40, y: 225))
        try await eventually { library.model.selection.photos == 2 }
        try window?.send(.leftMouseUp, at: CGPoint(x: 40, y: 225))
    }

    func testAClickChangesOnePhoto() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        _ = try await open(library)
        let clicked = try await library.tile(4)
        try click(CGPoint(x: 150, y: 150))
        try await eventually { library.model.selection.photos == 1 }
        let selected = try await library.tile(4)
        XCTAssertEqual(selected.id, clicked.id)
        XCTAssertTrue(selected.selected)

        try await eventually { !library.model.gallerySelectionPending }
        try await Task.sleep(for: .milliseconds(300))
        try click(CGPoint(x: 150, y: 150))
        try await eventually { library.model.selection.photos == 0 }
    }

    func testAClickOpensAPhotoWhileNoneAreSelected() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let stage = try await open(library, selecting: false)
        try click(CGPoint(x: 150, y: 150))
        let clicked = try await library.tile(4)
        try await eventually { stage.opened == [clicked.id] }
        XCTAssertEqual(library.model.selection.photos, 0)
    }

    func testAPinchChangesTheSizeOfThePhotos() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let former = UserDefaults.standard.object(forKey: "galleryDensity")
        defer { UserDefaults.standard.set(former, forKey: "galleryDensity") }
        for selecting in [false, true] {
            UserDefaults.standard.set(3, forKey: "galleryDensity")
            _ = try await open(library, selecting: selecting)
            let middle = CGPoint(x: 150, y: 150)
            window?.pinch(.began, at: middle)
            for _ in 0 ..< 8 {
                try await Task.sleep(for: .milliseconds(40))
                window?.pinch(.changed, by: 0.2, at: middle)
            }
            window?.pinch(.ended, at: middle)
            try await eventually { UserDefaults.standard.integer(forKey: "galleryDensity") == 2 }
            window?.close()
        }
        XCTAssertEqual(library.model.selection.photos, 0)
    }

    func testAPhotoHasAMenuWhileNoneAreSelected() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        for (selecting, titles) in [(false, ["写真を選択", "お気に入りに追加", "共有", "写真を表示"]), (true, [])] {
            _ = try await open(library, selecting: selecting)
            XCTAssertEqual(try window?.menu(at: CGPoint(x: 150, y: 150)), titles)
            window?.close()
        }
    }

    func testScrollingStopsWhenTheSelectionEnds() async throws {
        let library = try await DatedLibrary(Array(0 ..< 600))
        let stage = try await open(library, records: true)
        try await drag(CGPoint(x: 50, y: 150), CGPoint(x: 60, y: 200), CGPoint(x: 60, y: 295))
        try await eventually { stage.swept > 30 }

        stage.selecting = false
        try await Task.sleep(for: .milliseconds(200))
        let before = stage.swept
        try await Task.sleep(for: .milliseconds(700))
        XCTAssertEqual(stage.swept, before)
    }

    private func open(
        _ library: DatedLibrary, by grouping: Grouping = .all, selecting: Bool = true, records: Bool = false
    ) async throws -> GridStage {
        let photos = try library.model.makeWindow(
            GalleryLayout(grouping: grouping, spec: BrowserOptions(filter: .all, query: "", sort: .newest)),
            reader: library.query
        )
        await photos.open()
        let stage = GridStage()
        stage.selecting = selecting
        window = OffscreenWindow(StagedGrid(stage: stage, model: library.model, window: photos, records: records))
        try await eventually { photos.visibleTile != nil }
        try await Task.sleep(for: .milliseconds(300))
        return stage
    }

    private func drag(_ points: CGPoint...) async throws {
        for (place, point) in points.enumerated() {
            try window?.send(place == 0 ? .leftMouseDown : .leftMouseDragged, at: point)
            try await Task.sleep(for: .milliseconds(40))
        }
    }

    private func click(_ point: CGPoint) throws {
        try window?.send(.leftMouseDown, at: point)
        try window?.send(.leftMouseUp, at: point)
    }
}
