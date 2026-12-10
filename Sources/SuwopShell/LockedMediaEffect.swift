public enum LockedMediaEffect: Sendable {
    case video(Video)
    case live(Live)

    public enum Video: Sendable {
        case inspect(ImmichLockedVideoPending)
        case renew(ImmichLockedVideoTicket, previous: Int64, lease: ImmichLockedVideoAcquisitionLease)
        case schedule(ImmichLockedVideoPending, ImmichLockedVideoAcquisitionLease)
        case quiesce(AssetKey, ImmichLockedVideoPending?)
        case release(generation: Int64, retryCleanup: Bool)
    }

    public enum Live: Sendable {
        case inspect(LockedMediaInspectionLiveData)
        case renew(ImmichLockedLiveTicket, previous: Int64, lease: ImmichLockedVideoAcquisitionLease)
        case schedule(ImmichLockedLivePending, ImmichLockedVideoAcquisitionLease)
        case quiesce(AssetKey, ImmichLockedLivePending?)
        case release(generation: Int64, retryCleanup: Bool)
    }
}

public extension AppleShellRoute.LockedMedia {
    func decode(_ data: JSONValue) throws -> LockedMediaEffect {
        switch self {
        case .inspectStorage:
            switch try data["inspection"].decode(LockedMediaInspection.self) {
            case let .video(inspection): return .video(.inspect(inspection.pending))
            case let .live(inspection): return .live(.inspect(inspection))
            }
        case .renewAcquisition: return try decodeRenewal(data)
        case .scheduleAcquisitionExpiry: return try decodeExpiry(data)
        case .quiesce:
            let key = try data["key"].decode(AssetKey.self)
            switch try data["owner"].decode(LockedMediaQuiescence.self) {
            case let .video(owner): return .video(.quiesce(key, owner.pending))
            case let .live(owner): return .live(.quiesce(key, owner.pending))
            }
        case .releaseGeneration: return try decodeRelease(data)
        }
    }

    private func decodeRelease(_ data: JSONValue) throws -> LockedMediaEffect {
        let generation = try data["generation"].decode(Int64.self)
        let retry = try data["retryCleanup"].decode(Bool.self)
        switch try data["kind"].decode(LockedMediaKind.self) {
        case .video: return .video(.release(generation: generation, retryCleanup: retry))
        case .live: return .live(.release(generation: generation, retryCleanup: retry))
        }
    }

    private func decodeRenewal(_ data: JSONValue) throws -> LockedMediaEffect {
        let previous = try data["previousLeaseID"].decode(Int64.self)
        let lease = try data["lease"].decode(ImmichLockedVideoAcquisitionLease.self)
        switch try data["ticket"].decode(LockedMediaTicket.self) {
        case let .video(ticket): return .video(.renew(ticket, previous: previous, lease: lease))
        case let .live(ticket): return .live(.renew(ticket, previous: previous, lease: lease))
        }
    }

    private func decodeExpiry(_ data: JSONValue) throws -> LockedMediaEffect {
        let lease = try data["lease"].decode(ImmichLockedVideoAcquisitionLease.self)
        switch try data["pending"].decode(LockedMediaPending.self) {
        case let .video(pending): return .video(.schedule(pending, lease))
        case let .live(pending): return .live(.schedule(pending, lease))
        }
    }
}

public extension ShellOperation {
    func lockedMediaEffect() throws -> LockedMediaEffect? {
        guard case let .immichLocked(.media(route)) = kind?.appleShellRoute else { return nil }
        return try route.decode(data ?? .null)
    }
}
