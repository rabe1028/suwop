import Foundation
import XCTest

#if os(macOS)
    class IsolatedHostFixtureTestCase: XCTestCase {
        override func setUpWithError() throws {
            try super.setUpWithError()
            guard ProcessInfo.processInfo.environment["SUWOP_HOST_FIXTURES_SANDBOXED"] == "1" else {
                throw CocoaError(.featureUnsupported, userInfo: [
                    NSLocalizedDescriptionKey: "Run make host-logic-test to isolate this fixture from the Mac user's databases.",
                ])
            }
        }
    }
#else
    typealias IsolatedHostFixtureTestCase = XCTestCase
#endif
