@testable import SuwopVRTHost
import XCTest

final class ReturnedLivePairOrderingTests: XCTestCase {
    @MainActor func testStopCleansBlockedOrdinaryOriginal() async throws {
        let fixture = try ReturnedLivePairFixture()
        defer { fixture.stop() }
        let session = try await fixture.start().immichLocked
        let key = try XCTUnwrap(fixture.key)

        let requestsBeforePlay = fixture.transport.requests
        fixture.transport.holdOriginals = true
        session.ordinaryLivePair(type: "playOrdinaryLivePair", parent: key)
        try await fixture.settle {
            fixture.transport.requests > requestsBeforePlay && session.ordinaryLiveProgress?.canCancel == true
        }
        let progress = try XCTUnwrap(session.ordinaryLiveProgress)
        session.cancelOrdinaryLivePair(requestID: progress.requestID)

        do {
            try await fixture.settle { fixture.cleaned == 1 }
        } catch {
            XCTFail("Stop did not clean the held original: \(error)")
        }
        XCTAssertFalse(session.ordinaryLiveProgress?.canCancel ?? false)
    }
}
