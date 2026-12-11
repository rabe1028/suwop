import SuwopShell

@MainActor enum ImmichLockedLiveEffects {
    static func execute(
        _ type: AppleShellRoute.LockedLive, data: JSONValue, access: ImmichLockedLiveNativeAccess
    ) async throws -> JSONValue {
        switch type {
        case .readImmichLockedLiveMember: try await .from(access.read(
                data["read"].decode(ImmichLockedLiveRead.self)
            ))
        case .prepareImmichLockedLive: try await .from(access.prepare(
                data["ticket"].decode(ImmichLockedLiveTicket.self),
                originals: data["originals"].decode([ImmichLockedLiveOriginal].self)
            ))
        case .publishImmichLockedLive: try await .from(access.publish(
                data["ticket"].decode(ImmichLockedLiveTicket.self),
                publication: data["publication"].decode(ImmichLockedLivePublication.self)
            ))
        case .releaseImmichLockedLive: try await .from(access.release(
                data["pending"].decode(ImmichLockedLivePending.self),
                pairLeaseID: data["pairLeaseID"].decode(String?.self),
                retryCleanup: data["retryCleanup"].decode(Bool.self)
            ))
        }
    }

    static func execute(
        _ effect: LockedMediaEffect.Live,
        access: ImmichLockedLiveNativeAccess,
        receivedAt: ShellOperation.Receipt
    ) async throws -> JSONValue {
        switch effect {
        case let .inspect(inspection):
            return try await .from(access.inspect(
                inspection.pending,
                deadline: .init(
                    unixMilliseconds: inspection.quoteDeadlineUnixMilliseconds,
                    monotonic: receivedAt.deadline(remainingMilliseconds: inspection.remainingMilliseconds)
                )
            ))
        case let .renew(ticket, previous, lease):
            return try await .from(access.renew(ticket, previousLeaseID: previous, lease: lease))
        case let .schedule(pending, lease):
            try await access.schedule(pending, lease: lease)
        case let .quiesce(key, pending):
            try await access.quiesce(key: key, pending: pending)
        case let .release(generation, retryCleanup):
            try await access.release(generation: generation, retryCleanup: retryCleanup)
        }
        return .null
    }
}
