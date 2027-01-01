import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class PinTests: XCTestCase {
    private let person = Pin.person(.init(id: "p", scope: "s"))

    private func album(_ id: String) -> Pin {
        .album(.init(provider: .apple, scope: "test", albumID: id))
    }

    func testPinsSurviveARestartInTheirOrder() {
        var pins = Pins()
        for pin in [album("a"), person, .kind(.videos), person] {
            pins.add(pin)
        }
        XCTAssertEqual(pins.items, [album("a"), person, .kind(.videos)])
        XCTAssertEqual(Pins(rawValue: pins.rawValue), pins)
        XCTAssertEqual(
            pins.rawValue,
            #"[{"album":{"_0":{"albumID":"a","provider":"apple","scope":"test"}}},"# +
                #"{"person":{"_0":{"id":"p","scope":"s"}}},{"kind":{"_0":"videos"}}]"#
        )
    }

    func testPinsOfALaterVersionDoNotCostTheOthers() {
        let known = [person, .kind(.live)].reduce(into: Pins()) { $0.add($1) }
        let entries = known.rawValue.dropFirst().dropLast()
        let saved = ##"[{"trip":{"_0":1}},\##(entries),{"kind":{"_0":"unheard"}},7]"##
        XCTAssertEqual(Pins(rawValue: saved), known)
        XCTAssertNil(Pins(rawValue: #"{"version":2}"#))
    }

    func testAFullListTakesNoMorePins() {
        var pins = Pins()
        for index in 0 ... Pins.most {
            pins.add(album(String(index)))
        }
        XCTAssertEqual(pins.items.count, Pins.most)
        XCTAssertFalse(pins.contains(album(String(Pins.most))))
        pins.remove([album("0")])
        XCTAssertFalse(pins.isFull)
    }

    func testPinsThatAreNotShownKeepTheirPlacesInAReorder() {
        var pins = [album("a"), album("hidden"), album("b"), album("c")].reduce(into: Pins()) { $0.add($1) }
        pins.reorder([album("c"), album("a"), album("b")])
        XCTAssertEqual(pins.items, [album("c"), album("hidden"), album("a"), album("b")])
    }

    @MainActor func testPinsAreNamedByTheCatalogAlone() async throws {
        let library = try await DatedLibrary([0, 1])
        let known = AssetPerson(id: "p", name: "はな")
        try await library.contain([0, 1], facts: [0: AssetMetadata(people: [known])])
        try await library.collect([0])
        let someone = PersonKey(id: "p", scope: "test")
        let missing = album("missing")
        let pins = [.album(DatedLibrary.album), .person(someone), missing].reduce(into: Pins()) { $0.add($1) }
        let shown = try await PinnedItems.read(library.query, pins)
        XCTAssertEqual(shown.albums.values.map(\.title), ["Album"])
        XCTAssertEqual(shown.people.values.map(\.title), ["はな"])
        XCTAssertEqual(shown.gone, [missing])
        for secret in ["はな", "Album\""] {
            XCTAssertFalse(pins.rawValue.contains(secret))
        }

        try await library.contain([1])
        let withdrawn = try await PinnedItems.read(library.query, pins)
        XCTAssertTrue(withdrawn.albums.isEmpty)
        XCTAssertTrue(withdrawn.people.isEmpty)
        XCTAssertEqual(withdrawn.gone, [missing], "A pin without photos is not deleted")

        try await library.contain([0, 1], facts: [0: AssetMetadata(people: [known])])
        let back = try await PinnedItems.read(library.query, pins)
        XCTAssertEqual(back.albums.values.map(\.title), ["Album"])
        XCTAssertEqual(back.people.values.map(\.title), ["はな"])
    }
}
