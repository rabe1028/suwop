import Foundation
import SuwopShell
import Testing

@Test(arguments: [
    "requestImmichLockedVideo", "requestImmichLockedLive", "inspectImmichLiveResources",
    "retryPrivateMediaCleanup", "playOrdinaryLivePair",
])
func sessionReadsAndCleanupDoNotHoldTheCommandLane(eventType: String) {
    #expect(SessionDrain.isIndependent(eventType, media: false))
    #expect(SessionDrain.isIndependent(eventType, media: true))
}

@Test func sessionCheckLeavesTheLaneOnlyWhileMediaIsActive() {
    #expect(!SessionDrain.isIndependent("checkImmichLockedSession", media: false))
    #expect(SessionDrain.isIndependent("checkImmichLockedSession", media: true))
}

@Test(arguments: ["openImmichLocked", "closeImmichLocked", "stopImmichLockedLive", "unknown", nil] as [String?])
func otherSessionCommandsStayOrdered(eventType: String?) {
    #expect(!SessionDrain.isIndependent(eventType, media: false))
    #expect(!SessionDrain.isIndependent(eventType, media: true))
}

@Test func sessionEffectCancellationIsNotReportedAsAFailure() throws {
    let failure = ShellFailure(executionError: CancellationError(), failureMessage: "session unavailable")
    #expect(try JSONValue.from(failure)["type"].string == "cancelled")
}

@Test func sessionEffectFailureDoesNotForwardNativeErrorText() throws {
    let error = NSError(domain: NSCocoaErrorDomain, code: 4, userInfo: [
        NSFilePathErrorKey: "/private/staged-name.jpg",
        NSLocalizedDescriptionKey: "Failed to read staged-name.jpg",
    ])
    let failure = ShellFailure(executionError: error, failureMessage: "session unavailable")
    let wire = try JSONValue.from(failure)
    #expect(wire["type"].string == "failed")
    #expect(wire["data"].string == "session unavailable")
}
