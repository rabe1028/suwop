import Foundation
import SuwopShell

extension AppleShell {
    func thumbnail(
        _ key: AssetKey,
        immich: ImmichConnection?,
        amazonConnection: AmazonConnection? = nil,
        preview: Bool = false,
        framing: PhotoFraming = .square,
        in place: ImagePlace = .library
    ) async throws -> PlatformImage {
        let context = beginWorkflow()
        let revision = try await ordinaryContent.validate(key, in: place, context: context)
        if key.provider == .apple {
            let image = try await embeddingAppleStore(scope: key.scope).thumbnail(
                key,
                edge: preview ? 2048 : 360,
                preview: preview || framing == .whole
            )
            _ = try await ordinaryContent.validate(key, in: place, context: context, expectedRevision: revision)
            return image
        }
        if key.provider == .amazon {
            guard let amazonConnection else { throw PreviewLoadError.missingConnection }
            let request = try CoreBridge.utility(20, input: .object([
                "type": .string("preview"), "connection": .from(amazonConnection), "key": .from(key),
            ])).decode(AmazonRequest.self)
            let bytes = try await amazonHTTP.image(request)
            _ = try await ordinaryContent.validate(key, in: place, context: context, expectedRevision: revision)
            guard let image = PlatformImage(data: bytes) else { throw PreviewLoadError.invalidImage }
            return image
        }
        guard let immich, immich.scope == key.scope else {
            throw PreviewLoadError.missingConnection
        }
        let request = try await scopedImmichThumbnailRequest(
            key,
            binding: immich,
            context: context,
            revision: revision,
            preview: preview,
            in: place
        )
        _ = try await ordinaryContent.validate(key, in: place, context: context, expectedRevision: revision)
        let bytes = try await embeddingThumbnail(request)
        _ = try await ordinaryContent.validate(key, in: place, context: context, expectedRevision: revision)
        guard let image = PlatformImage(data: bytes) else { throw PreviewLoadError.invalidImage }
        return image
    }

    func scopedImmichThumbnailRequest(
        _ key: AssetKey,
        binding: ImmichConnection,
        context: ContentPresentationContext,
        revision: String?,
        preview: Bool,
        in place: ImagePlace = .library
    ) async throws -> HttpRequest {
        let fields = try await thumbnailFields(
            key,
            binding: binding,
            context: context,
            revision: revision,
            preview: preview,
            in: place
        )
        let request = try CoreBridge.utility(7, input: .object(fields)).decode(HttpRequest.self)
        #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
            guard request.method == "GET", request.url.hasPrefix(binding.settings.address + "/"),
                  request.headers["x-api-key"] == fields["key"]?.string
            else { throw SuwopError("Unexpected fixture raster request") }
        #endif
        return request
    }

    func thumbnailFields(
        _ key: AssetKey,
        binding: ImmichConnection,
        context: ContentPresentationContext,
        revision: String?,
        preview: Bool,
        in place: ImagePlace = .library
    ) async throws -> [String: JSONValue] {
        let connection = binding.settings
        let expectedScope = binding.scope
        #if SUWOP_PROVIDER_CONFIG_ACCEPTANCE
            guard let providerFixtureThumbnailCredential else { throw PreviewLoadError.missingConnection }
            let credential = try providerFixtureThumbnailCredential(connection)
        #else
            let account = connection.credentialID
            let credential = try await NativeKeychainRead.run { try Credentials.read(account) }
            _ = try await ordinaryContent.validate(key, in: place, context: context, expectedRevision: revision)
        #endif
        var fields: [String: JSONValue] = try [
            "address": .string(connection.address),
            "allowHTTP": .bool(connection.allowHTTP),
            "key": .string(credential),
            "assetKey": .from(key),
            "expectedScope": .string(expectedScope),
            "preview": .bool(preview),
            "version": .from(binding.version),
            "identityProbe": .bool(true),
        ]
        let identityRequest = try CoreBridge.utility(7, input: .object(fields)).decode(HttpRequest.self)
        let identity = try await immichThumbnailIdentity.response(
            scope: expectedScope,
            account: connection.credentialID,
            credential: credential
        ) { try await self.executeHTTP(identityRequest) }
        _ = try await ordinaryContent.validate(key, in: place, context: context, expectedRevision: revision)
        fields["identityProbe"] = .bool(false)
        fields["identity"] = try .from(identity)
        return fields
    }
}

/// Concurrent rasters of one account share a single identity probe. Changing the
/// credential value always forces a new probe.
@MainActor final class ImmichThumbnailIdentityCache {
    private struct Key: Hashable {
        let scope: String
        let account: String
        let credential: String
    }

    private struct Entry {
        let token: UUID
        let task: Task<HttpResponse, Error>
        var expires: ContinuousClock.Instant?
    }

    private var entries: [Key: Entry] = [:]

    func invalidate() {
        for entry in entries.values {
            entry.task.cancel()
        }
        entries.removeAll()
    }

    func response(
        scope: String,
        account: String,
        credential: String,
        load: @escaping @MainActor () async throws -> HttpResponse
    ) async throws -> HttpResponse {
        let now = ContinuousClock.now
        let key = Key(scope: scope, account: account, credential: credential)
        entries = entries.filter { $0.value.expires.map { $0 > now } ?? true }
        if let entry = entries[key] {
            return try await entry.task.value
        }
        let token = UUID()
        let task = Task { @MainActor in try await load() }
        entries[key] = Entry(token: token, task: task, expires: nil)
        do {
            let response = try await task.value
            if entries[key]?.token == token {
                if (200 ..< 300).contains(response.status) {
                    entries[key]?.expires = ContinuousClock.now.advanced(by: .seconds(30))
                } else {
                    entries.removeValue(forKey: key)
                }
            }
            return response
        } catch {
            if entries[key]?.token == token {
                entries.removeValue(forKey: key)
            }
            throw error
        }
    }
}
