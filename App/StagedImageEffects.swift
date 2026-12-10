import Foundation
import SuwopShell

struct NativeStagedImageTicket<Authority: Sendable>: Sendable {
    let ticket: StagedImageTicket
    let authority: Authority

    var requestID: String {
        ticket.requestID
    }

    var sceneID: String {
        ticket.sceneID
    }

    var generation: Int64 {
        ticket.generation
    }

    var key: AssetKey {
        ticket.key
    }

    var expectedRevision: String {
        ticket.expectedRevision
    }
}

typealias OrdinarySelectedImageTicket = NativeStagedImageTicket<OrdinarySelectedImageAuthority>
typealias ImmichLockedImageTicket = NativeStagedImageTicket<ImmichLockedImageAuthority>
typealias ProtectedImageTicket = NativeStagedImageTicket<ProtectedImageAuthority>

extension NativeStagedImageTicket where Authority == OrdinarySelectedImageAuthority {
    var proofID: String {
        authority.proofID
    }

    var kind: OrdinarySelectedImageKind {
        authority.kind
    }

    var request: HttpRequest {
        authority.request
    }
}

extension NativeStagedImageTicket where Authority == ImmichLockedImageAuthority {
    var entryID: String {
        authority.entryID
    }

    var grantID: String {
        authority.grantID
    }

    var request: HttpRequest {
        authority.request
    }
}

extension NativeStagedImageTicket where Authority == ProtectedImageAuthority {
    var entryID: String {
        authority.entryID
    }

    var grantID: String {
        authority.grantID
    }

    var kind: ProtectedImageKind {
        authority.kind
    }

    var remoteRequest: HttpRequest? {
        authority.remoteRequest
    }
}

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
            let native = OrdinarySelectedImageTicket(ticket: ticket, authority: authority)
            return try await action.run {
                try await ordinarySelectedAccess.read(native, http: http, context: context)
            } publish: {
                try await ordinarySelectedAccess.publish(
                    native,
                    stagedID: $0["stagedID"].decode(String.self),
                    context: context
                )
            }
        case let .immichLocked(authority):
            let native = ImmichLockedImageTicket(ticket: ticket, authority: authority)
            return try await action.run {
                try await immichLockedAccess.read(native, http: http)
            } publish: {
                try await immichLockedAccess.publish(native, stagedID: $0["stagedID"].decode(String.self))
            }
        case let .protected(authority):
            let native = ProtectedImageTicket(ticket: ticket, authority: authority)
            return try await action.run {
                try await protectedAccess.read(native, http: http)
            } publish: {
                try await protectedAccess.publish(native, stagedID: requiredString($0, "stagedID"))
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
