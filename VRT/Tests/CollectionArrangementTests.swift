@testable import SuwopVRTHost
import XCTest

final class CollectionArrangementTests: XCTestCase {
    func testOrderAndHiddenSectionsSurviveARestart() throws {
        var arrangement = CollectionArrangement()
        arrangement.move(from: [0], to: 3)
        arrangement.show(.trips, false)
        arrangement.move(.tools, by: -1)
        let restored = try XCTUnwrap(CollectionArrangement(rawValue: arrangement.rawValue))
        XCTAssertEqual(restored, arrangement)
        XCTAssertTrue(arrangement.rawValue.hasPrefix(#"{"hidden":["trips"],"order":["#), arrangement.rawValue)
        XCTAssertEqual(
            restored.shown,
            [.days, .albums, .pins, .people, .savedSearches, .memories, .map, .kinds, .tools, .recents]
        )
        arrangement.show(.trips, true)
        XCTAssertEqual(arrangement.shown.count, CollectionSection.allCases.count)
    }

    func testEveryKnownSectionAppearsOnceWhateverWasSaved() throws {
        let saved = #"{"order":["kinds","gone","kinds","albums","days"],"hidden":["gone","albums"]}"#
        let arrangement = try XCTUnwrap(CollectionArrangement(rawValue: saved))
        XCTAssertEqual(arrangement.order.count, CollectionSection.allCases.count)
        XCTAssertEqual(Set(arrangement.order), Set(CollectionSection.allCases))
        XCTAssertEqual(arrangement.order.prefix(2), [.pins, .kinds])
        XCTAssertEqual(arrangement.hidden, [.albums])
        let albums = try XCTUnwrap(arrangement.order.firstIndex(of: .albums))
        XCTAssertEqual(arrangement.order[albums + 1], .people, "An added section follows its usual neighbor")
        XCTAssertNil(CollectionArrangement(rawValue: "{"))
    }

    func testTheEndsOfTheListStopAMove() {
        var arrangement = CollectionArrangement()
        XCTAssertFalse(arrangement.canMove(.pins, by: -1))
        XCTAssertFalse(arrangement.canMove(.tools, by: 1))
        arrangement.move(.pins, by: -1)
        arrangement.move(.tools, by: 1)
        XCTAssertEqual(arrangement, CollectionArrangement())
    }
}
