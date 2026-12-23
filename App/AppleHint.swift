#if os(macOS)
    import Foundation
    import Photos
    import SuwopShell

    private struct HintInput: Decodable, Sendable {
        let key: AssetKey
        let revision: String
        let resource: String
        let bytes: Int64
        var request: HttpRequest

        static func validate(_ input: Self, library: URL) async throws -> String? {
            try Task.checkCancellation()
            guard PHPhotoLibrary.authorizationStatus(for: .readWrite) == .authorized else { throw CancellationError() }
            let asset = try ApplePhotosStore.fetch(input.key.assetID)
            let record = try ApplePhotosStore.describe(asset, scope: input.key.scope, fullAccess: true)
            guard record.revision == input.revision,
                  record.resources.contains(where: { $0.id == input.resource && $0.role.isOriginal })
            else { return nil }
            return try MacOriginalHint.lookup(
                library: library, assetID: input.key.assetID, resource: input.resource, bytes: input.bytes
            )
        }

        static func read(_ url: URL) async throws -> String {
            try Task.checkCancellation()
            return try MacOriginalHint.fingerprint(url)
        }
    }

    extension AppleShell {
        func appleHint(
            _ data: JSONValue, context: ContentPresentationContext, receipt: ShellOperation.Receipt
        ) async throws -> JSONValue {
            var input = try data.decode(HintInput.self)
            guard let library = hintLibrary, let authorization = input.request.ordinaryContentAuthorization,
                  authorization.sourceKeys.contains(input.key), input.bytes > 0
            else { throw CancellationError() }
            try appleStore(scope: input.key.scope).validate(input.key)
            _ = try await ordinaryContent.validate(
                keys: authorization.sourceKeys, context: context, expectedRevision: authorization.expectedRevision
            )
            guard let apple = try await LocalTelemetry.measure(
                .lookup,
                { try await HintInput.validate(input, library: library) }
            ) else { return .null }
            try Task.checkCancellation()
            guard library == hintLibrary,
                  CloudIndexBudget.capacity().permits(Int(input.bytes)) else { throw CancellationError() }
            let directory = try operationWorkspaces.create(id: UUID().uuidString)
            defer {
                let start = ProcessInfo.processInfo.systemUptime
                do { try operationWorkspaces.remove(path: directory) } catch {
                    LocalTelemetry.shared?.log(.cleanupFailed)
                }
                LocalTelemetry.shared?.staging(nil)
                LocalTelemetry.shared?.record(.cleanup, seconds: ProcessInfo.processInfo.systemUptime - start)
            }
            let url = URL(fileURLWithPath: directory).appendingPathComponent("original")
            input.request.downloadPath = url.path
            input.request.downloadByteLimit = input.bytes
            let response = try await LocalTelemetry.measure(.download) {
                try await self.authorizedHTTP(input.request, context: context, receivedAt: receipt)
            }
            LocalTelemetry.shared?.staging(url)
            let status = try response["status"].decode(Int64.self)
            LocalTelemetry.shared?.gauge(.hintHTTPStatus, status)
            guard status == 200 else {
                LocalTelemetry.shared?.log(.downloadRejected)
                return .object(["status": .number(Double(status))])
            }
            let hash = try await LocalTelemetry.measure(.checksum) { try await FileHashRequest.hintChecksum(url) }
            let remote = try await LocalTelemetry.measure(.fingerprint) { try await HintInput.read(url) }
            try Task.checkCancellation()
            guard library == hintLibrary, try await LocalTelemetry.measure(
                .revalidate,
                { try await HintInput.validate(input, library: library) }
            ) == apple
            else { throw CancellationError() }
            return .object([
                "apple": .string(apple), "remote": .string(remote),
                "sha1": .string(hash.sha1), "bytes": .number(Double(hash.bytes)),
            ])
        }
    }
#else
    import SuwopShell

    extension AppleShell {
        func appleHint(
            _: JSONValue, context _: ContentPresentationContext, receipt _: ShellOperation.Receipt
        ) async throws -> JSONValue {
            throw CancellationError()
        }
    }
#endif
