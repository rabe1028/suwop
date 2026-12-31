@testable import SuwopVRTHost
import XCTest

@MainActor final class LiveTextTests: XCTestCase {
    private final class Desk {
        var waiting: [CheckedContinuation<Int, Never>] = []
        var shown: [Int?] = []
    }

    private let desk = Desk()

    func testUsefulReadingOffersTheHighlight() async throws {
        let (reader, liveText) = (reader(), LiveText())
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        XCTAssertFalse(liveText.isAvailable)
        desk.waiting[0].resume(returning: 1)
        try await eventually { liveText.isAvailable }
        XCTAssertEqual(desk.shown, [nil, 1])
    }

    func testPictureWithoutTextOffersNothing() async throws {
        let (reader, liveText) = (reader(), LiveText())
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        desk.waiting[0].resume(returning: 0)
        try await eventually { self.desk.shown.count == 2 }
        XCTAssertFalse(liveText.isAvailable)
        XCTAssertEqual(desk.shown, [nil, nil])
    }

    func testReadingOfAReplacedPictureIsDiscarded() async throws {
        let (reader, liveText) = (reader(), LiveText())
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 2 }
        desk.waiting[1].resume(returning: 2)
        try await eventually { liveText.isAvailable }
        desk.waiting[0].resume(returning: 1)
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(desk.shown, [nil, nil, 2])
    }

    func testReadingAfterThePageIsLeftIsDiscarded() async throws {
        let (reader, liveText) = (reader(), LiveText())
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        reader.follow(PlatformImage(), for: nil)
        desk.waiting[0].resume(returning: 1)
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertFalse(liveText.isAvailable)
        XCTAssertEqual(desk.shown, [nil, nil])
    }

    func testLeftPageDoesNotEndTheNextOne() async throws {
        let (left, next, liveText) = (reader(), reader(), LiveText())
        left.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        desk.waiting[0].resume(returning: 1)
        try await eventually { liveText.isAvailable }
        liveText.isHighlighted = true
        next.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 2 }
        XCTAssertFalse(liveText.isHighlighted, "Another photo opens without the highlight")
        desk.waiting[1].resume(returning: 2)
        try await eventually { liveText.isAvailable }
        left.stop()
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertTrue(liveText.isAvailable)
    }

    func testSharperPictureKeepsTheHighlight() async throws {
        let (reader, liveText) = (reader(), LiveText())
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        desk.waiting[0].resume(returning: 1)
        try await eventually { liveText.isAvailable }
        liveText.isHighlighted = true
        reader.follow(PlatformImage(), for: liveText)
        try await eventually { self.desk.waiting.count == 2 }
        desk.waiting[1].resume(returning: 2)
        try await eventually { liveText.isAvailable }
        XCTAssertTrue(liveText.isHighlighted)
        reader.stop()
        try await eventually { !liveText.isAvailable }
        XCTAssertFalse(liveText.isHighlighted)
    }

    func testNothingIsReadWithoutSupport() async throws {
        let (reader, liveText) = (reader(isSupported: false), LiveText())
        reader.follow(PlatformImage(), for: liveText)
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertTrue(desk.waiting.isEmpty)
        XCTAssertFalse(liveText.isAvailable)
    }

    func testSamePictureIsReadOnce() async throws {
        let (reader, liveText, picture) = (reader(), LiveText(), PlatformImage())
        reader.follow(picture, for: liveText)
        try await eventually { self.desk.waiting.count == 1 }
        reader.follow(picture, for: liveText)
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(desk.waiting.count, 1)
        desk.waiting[0].resume(returning: 0)
    }

    func testTextTakesATouchOnlyWhereItStandsOut() {
        XCTAssertTrue(LiveText.takesTouch(isHighlighted: true, isOnItem: true, hasSelection: false))
        XCTAssertTrue(LiveText.takesTouch(isHighlighted: true, isOnItem: false, hasSelection: true))
        XCTAssertFalse(LiveText.takesTouch(isHighlighted: true, isOnItem: false, hasSelection: false))
        XCTAssertFalse(LiveText.takesTouch(isHighlighted: false, isOnItem: true, hasSelection: false))
    }

    private func reader(isSupported: Bool = true) -> PictureReader<Int> {
        PictureReader(
            isSupported: isSupported,
            delay: .zero,
            read: { [desk] _ in await withCheckedContinuation { desk.waiting.append($0) } },
            isUseful: { $0 > 0 },
            show: { [desk] in desk.shown.append($0) }
        )
    }
}
