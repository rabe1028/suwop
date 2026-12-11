import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class StagedRasterAuthorityTests: XCTestCase {
    @MainActor func testPublishMatchesTheReadBindingAndReleasedRasterCannotBeServed() async throws {
        let raster = StagedRasterAuthority<PrivateRasterScope, Void>()
        let binding = binding(revision: "current")
        let result = try await raster.read(binding, context: ()) {} requireCurrent: { _ in } fetch: {
            StagedRaster(image: PlatformImage(), access: .protected(nil))
        }

        do {
            _ = try await raster.publish(self.binding(revision: "other"), stagedID: result.stagedID) {} result: {
                $0.result(stagedID: result.stagedID)
            }
            XCTFail("A different revision must not publish a retained raster")
        } catch is CancellationError {}
        let published = try await raster.publish(binding, stagedID: result.stagedID) {} result: {
            $0.result(stagedID: result.stagedID)
        }
        XCTAssertEqual(published.requestID, result.requestID)
        XCTAssertEqual(published.stagedID, result.stagedID)
        XCTAssertEqual(published.fullAccess, true)
        _ = try await raster.image(stagedID: result.stagedID, matches: { $0 == binding }, validate: { _ in })
        do {
            _ = try await raster.image(stagedID: result.stagedID) {
                $0 == binding
            } validate: { _ in
                raster.release(stagedID: result.stagedID)
            }
            XCTFail("A released raster must not be served after validation")
        } catch is CancellationError {}
    }

    @MainActor func testRevocationDiscardsACancelledFetchEvenIfItsProviderReturnsRaster() async throws {
        let raster = StagedRasterAuthority<PrivateRasterScope, Void>()
        let binding = binding(revision: "current")
        let started = AsyncStream<CheckedContinuation<Void, Never>>.makeStream()
        let read = Task {
            try await raster.read(binding, context: ()) {} requireCurrent: { _ in } fetch: {
                await withCheckedContinuation { started.continuation.yield($0) }
                return StagedRaster(image: PlatformImage())
            }
        }
        var events = started.stream.makeAsyncIterator()
        let resume = await events.next()
        raster.revoke { $0 == binding }
        resume?.resume()
        do {
            _ = try await read.value
            XCTFail("A revoked read must not stage a raster")
        } catch is CancellationError {}
    }

    private func binding(revision: String) -> StagedRasterBinding<PrivateRasterScope> {
        let ticket = StagedImageTicket(
            authority: .protected(.init(entryID: "entry", grantID: "grant", kind: .preview)),
            expectedRevision: revision,
            generation: 1,
            key: AssetKey(provider: .apple, scope: "library", assetID: "asset"),
            requestID: "request",
            sceneID: "scene"
        )
        return StagedRasterBinding(ticket, scope: .init(entryID: "entry", grantID: "grant"))
    }
}
