import XCTest

final class LibraryRecordsUITests: XCTestCase, LibraryDriving {
    @MainActor func testEveryRecordOpensFromTheLibraryAndCloses() {
        openLibrary()
        for screen in ["転送履歴・移動確認", "接続設定"] {
            opens(screen)
        }
        for screen in [
            "Apple の削除と復元", "Apple の非表示", "Immich のゴミ箱", "Immich のアーカイブ", "Immich のロック写真",
            "Live Photo の再生", "保護した写真", "取り込みと複製", "編集の貼り付け",
        ] {
            opens(screen, among: "recordsMenu")
        }
    }

    @MainActor func testAFailureIsToldOnTheScreenItHappenedOn() {
        openLibrary()
        open("接続設定")
        let address = app.textFields["https://immich.example.com"]
        XCTAssertTrue(address.waitUntilReady(timeout: 10))
        address.tap()
        address.typeText("photos")
        app.secureTextFields["API キー"].tap()
        app.secureTextFields["API キー"].typeText("key")
        app.buttons["immichSave"].tap()
        let alert = app.alerts["操作を完了できませんでした"]
        XCTAssertTrue(alert.waitForExistence(timeout: 10))
        alert.buttons["閉じる"].tap()
        XCTAssertTrue(alert.waitUntilAbsent(timeout: 10))
        XCTAssertEqual(address.value as? String, "photos")
        app.buttons["閉じる"].firstMatch.tap()
        XCTAssertTrue(address.waitUntilAbsent(timeout: 10))

        open("Immich のゴミ箱", among: "recordsMenu")
        XCTAssertTrue(app.staticTexts["Immich に接続してください。"].waitForExistence(timeout: 10))
        app.buttons["閉じる"].firstMatch.tap()
        XCTAssertFalse(alert.waitForExistence(timeout: 2))
    }

    @MainActor func testAFailureIsToldOverThePhotoItConcerns() {
        openLibrary()
        openPhoto(photo(at: 2))
        app.buttons["お気に入りに追加"].firstMatch.tap()
        let alert = app.alerts["操作を完了できませんでした"]
        XCTAssertTrue(alert.waitForExistence(timeout: 10))
        alert.buttons["閉じる"].tap()
        XCTAssertTrue(alert.waitUntilAbsent(timeout: 10))
        XCTAssertEqual(place, 3)
        closePhoto()
        XCTAssertFalse(alert.waitForExistence(timeout: 2))
    }

    @MainActor func testAFailureIsToldAfterItsSheetHasClosed() {
        openLibrary()
        app.tabBars.buttons["コレクション"].tap()
        app.buttons["createAlbum"].firstMatch.tap()
        let title = app.textFields["albumTitle"]
        XCTAssertTrue(title.waitUntilReady(timeout: 10))
        title.tap()
        title.typeText("作成できないアルバム")
        app.buttons["作成"].tap()
        let alert = app.alerts["操作を完了できませんでした"]
        XCTAssertTrue(alert.waitForExistence(timeout: 10))
        XCTAssertFalse(title.exists)
        alert.buttons["閉じる"].tap()
        XCTAssertTrue(alert.waitUntilAbsent(timeout: 10))
    }

    @MainActor private func opens(_ screen: String, among menu: String? = nil) {
        open(screen, among: menu)
        let close = app.buttons["閉じる"].firstMatch
        XCTAssertTrue(close.waitUntilReady(timeout: 10), screen)
        close.tap()
        XCTAssertTrue(close.waitUntilAbsent(timeout: 10), screen)
    }

    @MainActor private func open(_ screen: String, among menu: String? = nil) {
        XCTAssertTrue(app.buttons["galleryOptions"].waitUntilReady(timeout: 10), screen)
        app.buttons["galleryOptions"].tap()
        if let menu {
            XCTAssertTrue(app.buttons[menu].waitUntilReady(timeout: 5), screen)
            app.buttons[menu].tap()
        }
        XCTAssertTrue(app.buttons[screen].firstMatch.waitUntilReady(timeout: 5), screen)
        app.buttons[screen].firstMatch.tap()
    }
}
