import Foundation
import XCTest

final class PhotoKitAcceptanceTests: XCTestCase {
    private let phases = [
        "seed",
        "saved",
        "paste-lost",
        "resolve",
        "pasted",
        "revert",
        "original",
        "metadata-save",
        "metadata-restart",
        "metadata-restore",
        "metadata-description-restart",
        "metadata-final-restart",
        "collections",
        "current-media",
        "import-formats",
        "import-create",
        "import-restart",
        "import-lost",
        "import-lost-restart",
        "trash-cancel",
        "trash-native-cancel",
        "trash",
        "trash-lost",
        "trash-inspect",
        "visibility-hide",
        "visibility-hidden",
        "visibility-restore",
        "product-visibility-hide",
        "product-visibility-hidden",
        "product-visibility-inspect",
        "product-visibility-restore",
    ]

    @MainActor func testNativeEditsPasteLostResponseReconciliationAndReversionSurviveAppRelaunch() {
        let app = XCUIApplication()
        for phase in phases {
            app.launchArguments = ["--native-acceptance", phase]
            app.launch()
            let result = app.staticTexts["nativeAcceptanceResult"]
            if phase == "seed" {
                XCTAssertTrue(waitForSeed(app, result: result), phase)
            } else {
                XCTAssertTrue(wait(timeout: 15) { result.exists }, phase)
                guard answerNativeConfirmation(phase, app: app, result: result) else {
                    app.terminate()
                    return
                }
                XCTAssertTrue(wait(timeout: 120) { result.exists && result.label != "RUNNING" }, phase)
            }
            let screenshot = XCTAttachment(screenshot: app.screenshot())
            screenshot.name = "photokit-\(phase)"
            screenshot.lifetime = .keepAlways
            add(screenshot)
            XCTAssertEqual(result.label, "PASS \(phase)", result.label)
            if result.label == "PASS \(phase)" {
                print("PHOTOKIT_PASS \(phase)")
                if phase == "visibility-hide" {
                    let outcome = app.staticTexts["nativeVisibilityOutcome"].label
                    XCTAssertEqual(outcome, "applied")
                    print("PHOTOKIT_VISIBILITY_HIDE \(outcome)")
                }
                if phase == "product-visibility-hide" {
                    let outcome = app.staticTexts["nativeVisibilityOutcome"].label
                    XCTAssertEqual(outcome, "applied")
                    print("PHOTOKIT_PRODUCT_VISIBILITY_HIDE \(outcome)")
                }
                if phase == "product-visibility-restore" {
                    let evidence = app.staticTexts["nativeVisibilityEvidence"].label
                    XCTAssertTrue(["unhide-readback", "photos-handoff-required"].contains(evidence))
                    print("PHOTOKIT_PRODUCT_VISIBILITY \(evidence)")
                }
                if phase == "visibility-restore" {
                    let evidence = app.staticTexts["nativeVisibilityEvidence"].label
                    XCTAssertTrue(["unhide-readback", "photos-handoff-required"].contains(evidence))
                    print("PHOTOKIT_VISIBILITY \(evidence)")
                }
            }
            if result.label != "PASS \(phase)" {
                app.terminate()
                return
            }
            app.terminate()
        }
    }

    @MainActor private func waitForSeed(_ app: XCUIApplication, result: XCUIElement) -> Bool {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let title = NSPredicate(format: "label CONTAINS %@", "SuwopPhotoKitHost")
        let fullAccess = NSPredicate(format: "label IN %@", [
            "Allow Full Access", "Allow access to all Photos",
            "フルアクセスを許可", "すべての写真へのアクセスを許可", "すべての写真",
        ])
        let approvals = [app, springboard].map { surface in
            surface.alerts.containing(title).firstMatch.buttons.matching(fullAccess).firstMatch
        }
        var attempts = 0
        var nextAttempt = TimeInterval.zero
        return wait(timeout: 120) {
            if result.exists, result.label != "RUNNING" {
                return true
            }
            let now = ProcessInfo.processInfo.systemUptime
            guard attempts < 3, now >= nextAttempt,
                  let approval = approvals.first(where: { $0.exists && $0.isEnabled && $0.isHittable })
            else { return false }
            attempts += 1
            approval.tap()
            // A just-presented system alert can swallow the first tap. Check the
            // same scoped control again only if seed is pending and the alert persists.
            nextAttempt = ProcessInfo.processInfo.systemUptime + 3
            print("PHOTOKIT_SEED_FULL_ACCESS_ATTEMPT=\(attempts)")
            return false
        }
    }

    @MainActor private func answerNativeConfirmation(
        _ phase: String, app: XCUIApplication, result: XCUIElement
    ) -> Bool {
        switch phase {
        case "collections": answerCollectionDeletion(app, result: result)
        case "trash-native-cancel", "trash", "trash-lost":
            answerNativeDeletion(app, cancel: phase == "trash-native-cancel")
        case "visibility-hide", "product-visibility-hide":
            answerNativeVisibility(app, hide: true, result: result)
        case "visibility-restore", "product-visibility-restore":
            answerNativeVisibility(app, hide: false, result: result)
        default: true
        }
    }

    @MainActor private func answerCollectionDeletion(_ app: XCUIApplication, result: XCUIElement) -> Bool {
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let deadline = Date().addingTimeInterval(120)
        let fixture = "Suwop collection fixture [0-9A-Fa-f]{8}(?:-[0-9A-Fa-f]{4}){3}-[0-9A-Fa-f]{12}"
        repeat {
            for surface in [app, springboard] {
                for alert in surface.alerts.allElementsBoundByIndex {
                    let texts = alert.staticTexts.allElementsBoundByIndex.map(\.label)
                    let folder = texts.contains { text in
                        text.contains("SuwopPhotoKitHost") && text
                            .range(of: fixture, options: .regularExpression) != nil &&
                            (text
                                .range(of: "delete (?:the )?folder", options: [.regularExpression, .caseInsensitive]) !=
                                nil ||
                                (text.contains("フォルダ") && text.contains("削除")))
                    }
                    let keepsPhotos = texts.contains {
                        $0.lowercased().contains("the photos will not be deleted") || $0.contains("写真は削除されません")
                    }
                    guard folder, keepsPhotos else { continue }
                    let button = alert.buttons.matching(NSPredicate(format: "label IN %@", ["Delete", "削除"])).firstMatch
                    guard button.exists, button.isHittable else { continue }
                    button.tap()
                    return true
                }
            }
            if result.exists, result.label != "RUNNING" {
                return result.label == "PASS collections"
            }
            _ = springboard.alerts.firstMatch.waitForExistence(timeout: 0.25)
        } while Date() < deadline
        XCTFail("Missing generated-folder deletion confirmation with explicit photo preservation.")
        print(app.debugDescription)
        print(springboard.debugDescription)
        return false
    }

    @MainActor private func answerNativeVisibility(
        _ app: XCUIApplication, hide: Bool, result: XCUIElement
    ) -> Bool {
        let labels = hide ? ["Hide", "非表示"] : ["Unhide", "再表示"]
        let action = NSPredicate(format: "label IN %@", labels)
        let refusal = NSPredicate(format: "label IN %@", ["Don’t Allow", "Don't Allow", "許可しない"])
        let title = NSPredicate(format: "label CONTAINS %@", "SuwopPhotoKitHost")
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let deadline = Date().addingTimeInterval(120)
        repeat {
            for surface in [app, springboard] {
                let alert = surface.alerts.containing(title).firstMatch
                guard alert.waitForExistence(timeout: 0.5),
                      alert.buttons.matching(refusal).firstMatch.exists
                else { continue }
                let button = alert.buttons.matching(action).firstMatch
                guard button.exists else { continue }
                button.tap()
                return true
            }
            if result.exists, result.label != "RUNNING" {
                // Protected Hidden assets take the Photos handoff branch without
                // requesting Unhide. Only the verified phase result can skip a prompt.
                let evidence = app.staticTexts["nativeVisibilityEvidence"]
                let restored = !hide && ["PASS visibility-restore", "PASS product-visibility-restore"]
                    .contains(result.label)
                let verified = evidence.exists && ["unhide-readback", "photos-handoff-required"]
                    .contains(evidence.label)
                let productHide = hide && result.label == "PASS product-visibility-hide" &&
                    app.staticTexts["nativeVisibilityOutcome"].label == "applied"
                if productHide || (restored && verified) {
                    return true
                }
                break
            }
        } while Date() < deadline
        XCTFail("Missing native visibility confirmation or verified restore result: \(labels)")
        print(app.debugDescription)
        print(springboard.debugDescription)
        return false
    }

    @MainActor private func answerNativeDeletion(_ app: XCUIApplication, cancel: Bool) -> Bool {
        let title = NSPredicate(format: "label CONTAINS %@", "SuwopPhotoKitHost")
        let deletion = NSPredicate(format: "label IN %@", ["Delete", "削除"])
        let refusal = NSPredicate(format: "label IN %@", ["Don’t Allow", "Don't Allow", "許可しない"])
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let alerts = [app, springboard].map { $0.alerts.containing(title).firstMatch }
        var attempts = 0
        var nextAttempt = TimeInterval.zero
        // A newly presented PhotoKit alert can swallow a tap. Only retry
        // refusal, and only while the host's deletion alert is still present.
        if wait(timeout: 10, until: {
            guard let alert = alerts.first(where: {
                $0.exists && $0.buttons.matching(deletion).firstMatch.exists &&
                    $0.buttons.matching(refusal).firstMatch.exists
            }) else { return attempts > 0 }
            let now = ProcessInfo.processInfo.systemUptime
            guard attempts < 2, now >= nextAttempt else { return false }
            let button = alert.buttons.matching(cancel ? refusal : deletion).firstMatch
            guard button.isEnabled, button.isHittable else { return false }
            button.tap()
            if !cancel {
                return true
            }
            attempts += 1
            nextAttempt = now + 3
            return false
        }) {
            return true
        }
        XCTFail("Native deletion confirmation did not complete (cancel=\(cancel)).")
        print(app.debugDescription)
        print(springboard.debugDescription)
        return false
    }

    @MainActor private func wait(timeout: TimeInterval, until condition: () -> Bool) -> Bool {
        let deadline = ProcessInfo.processInfo.systemUptime + timeout
        repeat {
            if condition() {
                return true
            }
            let remaining = deadline - ProcessInfo.processInfo.systemUptime
            if remaining <= 0 {
                return false
            }
            Thread.sleep(forTimeInterval: min(0.1, remaining))
        } while true
    }
}
