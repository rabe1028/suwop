import Foundation

public final class FileDownloadGate: Sendable {
    private let file: FileHandle
    private let url: URL
    private let gate: CallbackGate<Void>

    public init(url: URL, cancelRequest: @escaping @Sendable (Int32) -> Void) throws {
        self.url = url
        gate = CallbackGate(completion: .retainAndCancelOnFailure, cancelRequest: cancelRequest)
        guard FileManager.default.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o600])
        else { throw SuwopError("原本の保存ファイルを作成できません。") }
        file = try FileHandle(forWritingTo: url)
    }

    public func install(_ continuation: CheckedContinuation<Void, Error>) {
        gate.install(continuation)
    }

    public func setRequest(_ id: Int32) {
        gate.setRequest(id)
    }

    /// Construct these callbacks outside the caller's actor context. PhotoKit's
    /// legacy completion types do not express their background executor.
    public var receivedData: @Sendable (Data) -> Void {
        { self.append($0) }
    }

    public var completed: @Sendable (Error?) -> Void {
        { self.finish(error: $0) }
    }

    public func append(_ data: Data) {
        do {
            try gate.withPending { try file.write(contentsOf: data) }
        } catch {
            finish(error: error)
        }
    }

    public func finish(error: Error? = nil) {
        gate.finish {
            var failure = error
            do {
                try file.close()
            } catch {
                failure = failure ?? error
            }
            if let failure {
                try? FileManager.default.removeItem(at: url)
                return .failure(failure)
            }
            return .success(())
        }
    }

    public func cancel() {
        finish(error: CancellationError())
    }
}
