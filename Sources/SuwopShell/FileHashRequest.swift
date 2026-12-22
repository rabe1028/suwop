import CSuwop
import Foundation

/// Immutable handle; Rust owns the atomic flag and checks it between streamed reads.
public final class FileHashRequest: Sendable {
    private let handle: UInt64
    public init() throws {
        handle = suwop_hash_new()
        guard handle != 0 else { throw SuwopError("ハッシュ計算を初期化できません。") }
    }

    deinit { suwop_hash_drop(handle) }

    public func cancel() {
        suwop_hash_cancel(handle)
    }

    public func read(_ url: URL) throws -> HashResult {
        try CoreBridge.utility(4, input: .object([
            "path": .string(url.path),
            "cancellation": .string(String(handle)),
        ])).decode(HashResult.self)
    }

    /// Read only the Immich checksum and size. A hint cannot supply a transfer signature.
    public static func hintChecksum(_ url: URL) async throws -> (sha1: String, bytes: Int64) {
        try Task.checkCancellation()
        let request = try FileHashRequest()
        return try await withTaskCancellationHandler {
            let hash = try CoreBridge.utility(30, input: .object([
                "path": .string(url.path),
                "cancellation": .string(String(request.handle)),
            ]))
            try Task.checkCancellation()
            return try (hash["sha1"].decode(String.self), hash["bytes"].decode(Int64.self))
        } onCancel: {
            request.cancel()
        }
    }

    public func readAmazon(_ url: URL) throws -> AmazonHash {
        try CoreBridge.utility(21, input: .object([
            "path": .string(url.path), "cancellation": .string(String(handle)),
        ])).decode(AmazonHash.self)
    }
}
