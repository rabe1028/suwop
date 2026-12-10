import SuwopShell

@MainActor enum ImmichLockedVideoEffects {
    static func execute(
        _ type: AppleShellRoute.LockedVideo, data: JSONValue, access: ImmichLockedVideoNativeAccess
    ) async throws -> JSONValue {
        switch type {
        case .readImmichLockedVideo: return try await .from(access.read(
                data["ticket"].decode(ImmichLockedVideoTicket.self)
            ))
        case .prepareImmichLockedVideo: return try await .from(access.prepare(
                data["ticket"].decode(ImmichLockedVideoTicket.self), stagedID: data["stagedID"].decode(String.self)
            ))
        case .retireImmichLockedVideoPending:
            let join = try access.retireCapturedPending(
                data["pending"].decode(ImmichLockedVideoPending.self),
                deadline: ContinuousClock.now.advanced(by: .seconds(5)),
                retryCleanup: data["retryCleanup"].decode(Bool.self)
            )
            try await join.value
            return .null
        case .releaseImmichLockedVideo:
            try await access.release(
                data["pending"].decode(ImmichLockedVideoPending.self),
                leaseID: data["leaseID"].decode(String.self),
                retryCleanup: data["retryCleanup"].decode(Bool.self)
            )
            return .null
        }
    }

    static func execute(
        _ effect: LockedMediaEffect.Video,
        access: ImmichLockedVideoNativeAccess,
        receivedAt: ShellOperation.Receipt
    ) async throws -> JSONValue {
        switch effect {
        case let .inspect(pending):
            return try await .from(access.inspect(pending, receivedAt: receivedAt))
        case let .renew(ticket, previous, lease):
            return try await .from(access.renew(ticket, previousLeaseID: previous, lease: lease))
        case let .schedule(pending, lease):
            try await access.scheduleAcquisitionExpiry(pending, lease: lease)
        case let .quiesce(key, pending):
            try await access.quiesce(key: key, pending: pending)
        case let .release(generation, retryCleanup):
            try await access.release(generation: generation, retryCleanup: retryCleanup)
        }
        return .null
    }
}
