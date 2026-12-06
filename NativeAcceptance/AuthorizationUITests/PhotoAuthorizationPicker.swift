import CoreGraphics
import ImageIO
import XCTest

extension PhotoAuthorizationTests {
    @MainActor func generatedPickerTiles(
        in app: XCUIApplication, title: String
    ) throws -> [(marker: String, element: XCUIElement)] {
        let cells = app.images.matching(identifier: "PXGGridLayout-Info")
        guard cells.firstMatch.waitForExistence(timeout: 8) else {
            attachPicker(title, app)
            throw PhotoAuthorizationFailure("Missing native thumbnail images in \(title)")
        }
        attachPicker(title, app)
        let screenshot = XCUIScreen.main.screenshot()
        let source = try XCTUnwrap(CGImageSourceCreateWithData(screenshot.pngRepresentation as CFData, nil))
        let pixels = try XCTUnwrap(CGImageSourceCreateImageAtIndex(source, 0, nil))
        let bounds = app.frame
        let scale = CGAffineTransform(
            scaleX: CGFloat(pixels.width) / bounds.width,
            y: CGFloat(pixels.height) / bounds.height
        )
        return cells.allElementsBoundByIndex.compactMap { cell in
            let rect = cell.frame.offsetBy(dx: -bounds.minX, dy: -bounds.minY).applying(scale).integral
            guard let thumbnail = pixels.cropping(to: rect), let marker = fixtureMarker(thumbnail) else { return nil }
            return (marker, cell)
        }
    }

    /// Photos exposes thumbnails using OS-specific labels. Match the distinctive
    /// generated raster in the native picker, then confirm native ID and dimensions.
    private func fixtureMarker(_ image: CGImage) -> String? {
        guard let sample = CGContext(
            data: nil,
            width: 12,
            height: 12,
            bitsPerComponent: 8,
            bytesPerRow: 48,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ),
            let pixels = sample.data?.assumingMemoryBound(to: UInt8.self)
        else { return nil }
        sample.draw(image, in: CGRect(x: 0, y: 0, width: 12, height: 12))
        let grid = stride(from: 0, to: 12 * 48, by: 4)
        let light = grid.count { min(pixels[$0], pixels[$0 + 1], pixels[$0 + 2]) > 180 }
        guard light >= 30 else { return nil }
        // Relative channel contrast survives the dimming when a tile is selected.
        let red = grid.count { Int(pixels[$0]) - Int(max(pixels[$0 + 1], pixels[$0 + 2])) > 40 }
        let blue = grid.count { Int(pixels[$0 + 2]) - Int(max(pixels[$0], pixels[$0 + 1])) > 40 }
        if red >= 28, red > blue * 2 {
            return "red-landscape"
        }
        if blue >= 28, blue > red * 2 {
            return "blue-portrait"
        }
        return nil
    }

    @MainActor func chooseSettingsLimitedPhoto(_ settings: XCUIApplication, ui: PhotoAuthorizationSettingsUI) throws {
        let images = settings.images.matching(identifier: "PXGGridLayout-Info")
        // iOS 27 presents the picker several seconds after Limited is selected.
        if !images.firstMatch.waitForExistence(timeout: 10) {
            try ui.tapSettingsRow(
                settings, labels: ["Edit Selected Photos", "選択した写真を編集"], title: "Settings Limited picker"
            )
        }
        try choosePhoto(
            settings, marker: "red-landscape", title: "Select only generated red in Settings", recordSelection: true
        )
    }

    @MainActor func verifyCommittedLimitedSelection(
        in settings: XCUIApplication, ui: PhotoAuthorizationSettingsUI
    ) throws {
        try requireSettingsPickerDismissed(in: settings, after: "Update")
        try ui.tapSettingsRow(
            settings,
            labels: ["PHOTOS_MANUAL_SELECTION_BUTTON", "Edit Selected Photos", "選択した写真を編集"],
            title: "Reopen the fixture's committed Limited selection"
        )
        let tiles = try generatedPickerTiles(in: settings, title: "Reopened committed Settings picker")
        let red = tiles.filter { $0.marker == "red-landscape" }
        let blue = tiles.filter { $0.marker == "blue-portrait" }
        let selected = settings.images.matching(identifier: "PXGGridLayout-Info").allElementsBoundByIndex
            .filter(\.isSelected)
        guard red.count == 1, blue.count == 1, red.first?.element.isSelected == true,
              blue.first?.element.isSelected == false, selected.count == 1
        else {
            throw PhotoAuthorizationFailure(
                "The reopened Settings picker did not retain exactly the generated red selection."
            )
        }
        let cancel = settings.buttons["Cancel"]
        guard cancel.exists, cancel.isHittable else {
            throw PhotoAuthorizationFailure("The reopened Settings picker has no reachable Cancel action.")
        }
        cancel.tap()
        try requireSettingsPickerDismissed(in: settings, after: "Cancel")
    }

    @MainActor private func requireSettingsPickerDismissed(in settings: XCUIApplication, after action: String) throws {
        let editSelection = settings.buttons["PHOTOS_MANUAL_SELECTION_BUTTON"]
        let ready = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "exists == true AND hittable == true"), object: editSelection
        )
        guard settings.buttons["Update"].waitForNonExistence(timeout: 8),
              XCTWaiter.wait(for: [ready], timeout: 4) == .completed
        else {
            attachPicker("Settings picker did not dismiss after \(action)", settings)
            throw PhotoAuthorizationFailure("The fixture's Photos Settings did not become reachable after \(action).")
        }
        attachPicker("Fixture Photos Settings after picker \(action)", settings)
    }
}
