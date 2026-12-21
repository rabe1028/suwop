import CSuwop
import Foundation

public struct OriginalFingerprint: Decodable, Sendable {
    public let sha1: String
    public let bytes: Int64
}

/// Serializes PhotoKit's data, completion and cancellation callbacks. Rust
/// consumes each borrowed buffer synchronously, without accumulating chunks.
public final class FingerprintRequest: Sendable {
    private let handle: UInt64
    private let gate: CallbackGate<OriginalFingerprint>

    public init(cancelRequest: @escaping @Sendable (Int32) -> Void) throws {
        gate = CallbackGate(completion: .retainAndCancelOnFailure, cancelRequest: cancelRequest)
        handle = suwop_fingerprint_new()
        guard handle != 0 else { throw SuwopError("原本の照合を開始できません。") }
    }

    deinit { suwop_fingerprint_drop(handle) }

    public func install(_ continuation: CheckedContinuation<OriginalFingerprint, Error>) {
        gate.install(continuation)
    }

    public func setRequest(_ id: Int32) {
        gate.setRequest(id)
    }

    public func cancel() {
        gate.cancel()
    }

    public var receivedData: @Sendable (Data) -> Void {
        { self.append($0) }
    }

    public var completed: @Sendable (Error?) -> Void {
        { self.finish($0) }
    }

    private func append(_ data: Data) {
        guard !data.isEmpty else { return }
        do {
            try gate.withPending {
                let accepted = data.withUnsafeBytes { buffer in
                    suwop_fingerprint_feed(handle, buffer.bindMemory(to: UInt8.self).baseAddress, buffer.count)
                }
                guard accepted == 1 else { throw SuwopError("原本の照合に失敗しました。") }
            }
        } catch {
            finish(error)
        }
    }

    private func finish(_ error: Error?) {
        gate.finish {
            if let error {
                return .failure(error)
            }
            return Result {
                guard let value = suwop_fingerprint_finish(handle) else { throw SuwopError("原本が空です。") }
                defer { suwop_free(value) }
                return try JSONDecoder().decode(OriginalFingerprint.self, from: Data(String(cString: value).utf8))
            }
        }
    }
}
