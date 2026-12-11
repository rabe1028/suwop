import Foundation
import SuwopShell

extension AppleShell {
    func stagedImageEffect(
        _ route: AppleShellRoute.StagedImage, data: JSONValue, context: ContentPresentationContext
    ) async throws -> JSONValue {
        switch route {
        case .readStagedImage:
            return try await runRaster(.read, ticket: data["ticket"].decode(StagedImageTicket.self), context: context)
        case .publishStagedImage:
            return try await runRaster(
                .publish(data), ticket: data["ticket"].decode(StagedImageTicket.self), context: context
            )
        case .releaseStagedImage:
            switch try data["authority"].decode(StagedImageAuthorityKind.self) {
            case .ordinarySelected:
                try ordinarySelectedAccess.release(stagedID: data["stagedID"].decode(String.self))
            case .immichLocked:
                try immichLockedAccess.release(stagedID: data["stagedID"].decode(String.self))
            case .protected:
                try protectedAccess.release(stagedID: requiredString(data, "stagedID"))
            }
            return .null
        case .releaseAllStagedImages:
            switch try data["scope"].decode(StagedImageReleaseScope.self) {
            case let .ordinarySelected(scope):
                ordinarySelectedAccess.release(generation: scope.generation)
            case let .immichLocked(scope):
                immichLockedAccess.release(generation: scope.generation)
            case let .protected(scope):
                protectedAccess.release(grantID: scope.grantID)
            }
            return .null
        }
    }

    private func runRaster(
        _ action: RasterAction, ticket: StagedImageTicket, context: ContentPresentationContext
    ) async throws -> JSONValue {
        switch ticket.authority {
        case let .ordinarySelected(authority):
            try await action.run {
                try await ordinarySelectedAccess.read(ticket, authority: authority, http: http, context: context)
            } publish: {
                try await ordinarySelectedAccess.publish(
                    ticket,
                    authority: authority,
                    stagedID: $0["stagedID"].decode(String.self),
                    context: context
                )
            }
        case let .immichLocked(authority):
            try await action.run {
                try await immichLockedAccess.read(ticket, authority: authority, http: http)
            } publish: {
                try await immichLockedAccess.publish(
                    ticket,
                    authority: authority,
                    stagedID: $0["stagedID"].decode(String.self)
                )
            }
        case let .protected(authority):
            try await action.run {
                try await protectedAccess.read(ticket, authority: authority, http: http)
            } publish: {
                try await protectedAccess.publish(
                    ticket,
                    authority: authority,
                    stagedID: requiredString($0, "stagedID")
                )
            }
        }
    }
}

private enum RasterAction {
    case read
    case publish(JSONValue)

    @MainActor func run(
        read: () async throws -> StagedImageResult,
        publish: (JSONValue) async throws -> StagedImageResult
    ) async throws -> JSONValue {
        switch self {
        case .read: try await .from(read())
        case let .publish(data): try await .from(publish(data))
        }
    }
}
