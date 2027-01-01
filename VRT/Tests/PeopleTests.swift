import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class PeopleTests: XCTestCase {
    @MainActor func testEveryPersonHasACardThatOpensTheCountedPhotos() async throws {
        let library = try await DatedLibrary([0, 1, 2])
        let child = AssetPerson(id: "child", name: "はな")
        let parent = AssetPerson(id: "parent", name: "太郎")
        let stranger = AssetPerson(id: "stranger", name: "")
        try await library.contain(
            [0, 1, 2], facts: [
                0: AssetMetadata(people: [child, stranger]),
                1: AssetMetadata(people: [child, stranger, parent]),
                2: AssetMetadata(people: [stranger]),
            ]
        )
        let query = try library.query
        let first = try await personPage(query, after: nil, limit: 1)
        let rest = try await personPage(query, after: first.last, limit: 10)
        XCTAssertEqual((first + rest).map(\.title), ["はな", "太郎", "名前のない人物"])
        XCTAssertEqual((first + rest).map(\.count), [2, 1, 3])
        XCTAssertEqual(first.first?.cover?.key, DatedLibrary.key(0))
        for person in first + rest {
            let layout = try await query.layout(.init(grouping: .all, spec: person.photos))
            XCTAssertEqual(layout.total, person.count, person.title)
        }
        try await library.contain([2])
        let gone = try await query.people(.init(keys: first.map(\.key), limit: 1))
        XCTAssertTrue(gone.isEmpty)
    }
}
