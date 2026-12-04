import SuwopShell

extension ImmichLockedLibrarySession {
    static func drainsIndependently(_ type: String?, hasMedia: Bool) -> Bool {
        // A read cannot hold the lane needed by its renewal, Stop, or a replacement owner.
        switch type {
        case "checkImmichLockedSession": hasMedia
        case "requestImmichLockedVideo", "requestImmichLockedLive", "inspectImmichLiveResources",
             "retryPrivateMediaCleanup", "playOrdinaryLivePair": true
        default: false
        }
    }

    func retryPrivateMediaCleanup(_ recovery: PrivateMediaCleanupView) {
        guard recovery.state == .needsAttention, let id = recovery.recoveryID,
              let attempt = Int64(exactly: Double(recovery.expectedAttempt)), attempt == recovery.expectedAttempt,
              privateMediaCleanup
              .contains(where: { $0.recoveryID == id && $0.expectedAttempt == attempt && $0.state == .needsAttention })
        else { return }
        send([
            "type": .string("retryPrivateMediaCleanup"), "recoveryID": .string(id),
            "expectedAttempt": .number(Double(attempt)),
        ])
    }
}
