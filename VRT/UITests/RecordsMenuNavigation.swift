import XCTest

extension XCUIApplication {
    /// Opens the gallery options menu and its records submenu. Large text turns both
    /// into scrolling native menus, so each entry is revealed in its clipping viewport.
    @MainActor @discardableResult func openRecordsMenu(retryOpening: Bool = false) -> Bool {
        let menu = buttons["galleryOptions"]
        // While the viewer is dismissing, the gallery toolbar can exist behind it.
        let ready = XCTNSPredicateExpectation(
            predicate: NSPredicate { _, _ in menu.exists && menu.isEnabled && menu.isHittable },
            object: nil
        )
        guard XCTWaiter.wait(for: [ready], timeout: 10) == .completed else {
            XCTFail("Gallery options must be hittable before opening the records menu")
            return false
        }
        menu.tap()
        return tapNativeMenuItem(
            buttons["recordsMenu"],
            nearerBottom: true,
            presentationLabels: ["並べ替え", "新しい順", "古い順", "名前順"],
            reopeningFrom: retryOpening ? menu : nil
        )
    }

    /// Opens a record or guidance screen from the records submenu.
    @MainActor @discardableResult func openRecord(_ identifier: String, retryOpening: Bool = false) -> Bool {
        let nearerBottom = identifier == "immichLockedPhotosHistory" || identifier == "ordinaryLivePairHistory"
        return openRecordsMenu(retryOpening: retryOpening) && tapNativeMenuItem(
            recordsMenuItem(identifier),
            nearerBottom: nearerBottom,
            presentationLabels: ["取り込み・複製の記録"]
        )
    }

    /// iOS 27 publishes buttons inside a SwiftUI `Menu` by title only; the `Menu` keeps its identifier.
    @MainActor private func recordsMenuItem(_ identifier: String) -> XCUIElement {
        let titles = [
            "appleVisibilityHistory": "Apple Photos の非表示変更と再表示案内",
            "protectedPhotosHistory": "このアプリで保護した写真",
            "immichArchiveHistory": "Immich のアーカイブ変更記録",
            "ordinaryLivePairHistory": "Live Photo の通常再生",
            "immichLockedPhotosHistory": "Immich のロック写真",
        ]
        guard let title = titles[identifier] else {
            XCTFail("\(identifier) has no records menu title")
            return buttons[identifier]
        }
        return buttons.matching(NSPredicate(format: "identifier == %@ OR label == %@", identifier, title)).firstMatch
    }

    /// Taps an open native-menu item after revealing it inside the menu's clipping viewport.
    @MainActor func tapNativeMenuItem(
        _ item: XCUIElement,
        nearerBottom: Bool = false,
        presentationLabels: [String] = [],
        reopeningFrom opener: XCUIElement? = nil
    ) -> Bool {
        if !presentationLabels.isEmpty {
            let shown = buttons.matching(NSPredicate(format: "label IN %@", presentationLabels))
            let presented = {
                item.exists || shown.allElementsBoundByIndex.contains(where: \.isHittable)
            }
            var menuReady = waitUntilUI(timeout: opener == nil ? 5 : 3, condition: presented)
            if let opener {
                // The first tap can be absorbed during AX3 layout. Only retry opening the menu.
                for _ in 0 ..< 2 where !menuReady {
                    if presented() {
                        menuReady = true
                        break
                    }
                    guard opener.isEnabled, opener.isHittable else { break }
                    opener.tap()
                    menuReady = waitUntilUI(timeout: 3, condition: presented)
                }
            }
            guard menuReady else {
                XCTFail("The current native menu did not expose its initial actions")
                return false
            }
        } else {
            _ = item.waitUntilPresent(timeout: 5)
        }
        // These entries follow the first visible items in their respective menus.
        // Hint only the first search direction. The same bounds and reverse sweep still apply.
        guard WriteMenuScrollGesture.revealGalleryItem(item, in: self, discoverTowardBottom: nearerBottom),
              item.isEnabled, item.isHittable
        else {
            XCTFail("\(item) must be enabled and fully visible in the native menu viewport")
            return false
        }
        item.tap()
        return true
    }
}
