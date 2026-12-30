import Foundation

// All callback, registration and cancellation state is guarded by lock.
// Continuations and native task cancellation are invoked only after unlocking.
// swiftlint:disable:next no_force_sendable
public final class BoundedHTTPData: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    public struct LimitExceeded: UserFacingError {
        public var errorDescription: String? {
            "HTTP 応答がサイズ上限を超えています。"
        }
    }

    public struct DownloadLimitExceeded: UserFacingError {
        public var errorDescription: String? {
            "HTTP ダウンロードがサイズ上限を超えています。"
        }
    }

    public typealias DownloadObserver = @Sendable (_ download: UUID, _ received: Int64, _ expected: Int64) -> Void

    /// Follows the downloads of one operation, whichever effect starts them.
    @TaskLocal public static var downloadObserver: DownloadObserver?

    private let id = UUID()
    private let observer: DownloadObserver?
    private let lock = NSLock()
    private let limit: Int64
    private let allowRedirects: Bool
    private let downloadFile: URL?
    private var remaining: Int64
    private var bytes = Data()
    private var output: FileHandle?
    private var response: HTTPURLResponse?
    private var task: URLSessionTask?
    private var continuation: CheckedContinuation<(Data, HTTPURLResponse), Error>?
    private var result: Result<(Data, HTTPURLResponse), Error>?

    public convenience init(limit: Int, allowRedirects: Bool = true) {
        self.init(limit: Int64(max(0, limit)), allowRedirects: allowRedirects, downloadFile: nil)
    }

    private init(limit: Int64, allowRedirects: Bool, downloadFile: URL?) {
        self.limit = limit
        remaining = limit
        self.allowRedirects = allowRedirects
        self.downloadFile = downloadFile
        observer = downloadFile == nil ? nil : Self.downloadObserver
    }

    public static func load(
        _ request: URLRequest,
        session: URLSession,
        uploadFile: URL? = nil,
        limit: Int,
        allowRedirects: Bool = true,
        cancelOnCallerCancellation: Bool = true,
        submit: (@Sendable (URLSessionTask) throws -> Void)? = nil
    ) async throws -> (Data, HTTPURLResponse) {
        let receiver = BoundedHTTPData(limit: limit, allowRedirects: allowRedirects)
        return try await receiver.receive(
            request,
            session: session,
            uploadFile: uploadFile,
            cancelOnCallerCancellation: cancelOnCallerCancellation,
            submit: submit
        )
    }

    public static func download(
        _ request: URLRequest, session: URLSession, to destination: URL, limit: Int64
    ) async throws -> HTTPURLResponse {
        guard limit >= 0 else { throw SuwopError("HTTP ダウンロードのサイズ上限が不正です。") }
        let directory = destination.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let temporary = directory.appendingPathComponent(".suwop-download-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: temporary) }
        #if os(macOS)
            if LocalTelemetry.downloadingHint {
                LocalTelemetry.shared?.staging(temporary)
            }
        #endif
        let receiver = BoundedHTTPData(limit: limit, allowRedirects: true, downloadFile: temporary)
        let (_, response) = try await receiver.receive(request, session: session)
        if (200 ..< 300).contains(response.statusCode) {
            try Task.checkCancellation()
            try FileManager.default.moveItem(at: temporary, to: destination)
        }
        return response
    }

    private func receive(
        _ request: URLRequest,
        session: URLSession,
        uploadFile: URL? = nil,
        cancelOnCallerCancellation: Bool = true,
        submit: (@Sendable (URLSessionTask) throws -> Void)? = nil
    ) async throws -> (Data, HTTPURLResponse) {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let task = if let uploadFile {
                    session.uploadTask(with: request, fromFile: uploadFile)
                } else {
                    session.dataTask(with: request)
                }
                task.delegate = self
                start(task, continuation: continuation, submit: submit)
            }
        } onCancel: {
            if cancelOnCallerCancellation {
                self.stop()
            }
        }
    }

    private func start(
        _ task: URLSessionTask,
        continuation: CheckedContinuation<(Data, HTTPURLResponse), Error>,
        submit: (@Sendable (URLSessionTask) throws -> Void)?
    ) {
        lock.lock()
        if result == nil {
            do {
                if let submit {
                    try submit(task)
                } else {
                    task.resume()
                }
            } catch { result = .failure(error) }
        }
        guard let result else {
            self.task = task
            self.continuation = continuation
            lock.unlock()
            return
        }
        lock.unlock()
        task.cancel()
        continuation.resume(with: result)
    }

    public func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping (URLRequest?) -> Void
    ) {
        guard allowRedirects else { completionHandler(nil)
            return
        }
        guard let first = task.originalRequest?.url, let second = request.url else {
            completionHandler(nil)
            return
        }
        let input: JSONValue = .object([
            "first": .string(first.absoluteString), "second": .string(second.absoluteString),
        ])
        let allowed = (try? CoreBridge.utility(6, input: input).decode(Bool.self)) == true
        completionHandler(allowed ? request : nil)
    }

    public func urlSession(
        _ session: URLSession,
        dataTask: URLSessionDataTask,
        didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        guard let http = response as? HTTPURLResponse else {
            stop(.failure(SuwopError("HTTP 応答ではありません。")))
            completionHandler(.cancel)
            return
        }
        // Preserve error status without downloading an arbitrary error document.
        guard (200 ..< 300).contains(http.statusCode) else {
            stop(.success((Data(), http)))
            completionHandler(.cancel)
            return
        }
        guard !exceedsLimit(http) else {
            stop(.failure(limitError))
            completionHandler(.cancel)
            return
        }
        lock.lock()
        if result == nil {
            do {
                if let downloadFile {
                    guard FileManager.default.createFile(
                        atPath: downloadFile.path, contents: nil, attributes: [.posixPermissions: 0o600]
                    ) else { throw SuwopError("ダウンロード用の一時ファイルを作成できません。") }
                    output = try FileHandle(forWritingTo: downloadFile)
                }
                self.response = http
            } catch { result = .failure(error) }
        }
        let active = result == nil
        lock.unlock()
        completionHandler(active ? .allow : .cancel)
    }

    public func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        lock.lock()
        guard result == nil else {
            lock.unlock()
            return
        }
        // Count actual delivered bytes, including decompressed responses and
        // bodies whose Content-Length is absent or dishonest, before appending.
        do {
            guard Int64(data.count) <= remaining else { throw limitError }
            if let output {
                try output.write(contentsOf: data)
            } else {
                bytes.append(data)
            }
            remaining -= Int64(data.count)
            let received = limit - remaining
            let expected = response?.expectedContentLength ?? -1
            #if os(macOS)
                LocalTelemetry.shared?.add(.receivedBytes, data.count)
            #endif

            lock.unlock()
            observer?(id, received, expected)
        } catch {
            result = .failure(error)
            bytes = Data()
            lock.unlock()
            dataTask.cancel()
        }
    }

    public func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        lock.lock()
        let closed = Result { try output?.close() }
        output = nil
        let completed: Result<(Data, HTTPURLResponse), Error> = if let result {
            result
        } else if let error {
            .failure(error)
        } else if case let .failure(error) = closed {
            .failure(error)
        } else if let response {
            .success((bytes, response))
        } else {
            .failure(SuwopError("HTTP 応答を確認できません。"))
        }
        bytes = Data()
        let waiting = continuation
        continuation = nil
        self.task = nil
        lock.unlock()
        waiting?.resume(with: completed)
    }

    private var limitError: Error {
        downloadFile == nil ? LimitExceeded() : DownloadLimitExceeded()
    }

    private func exceedsLimit(_ response: HTTPURLResponse) -> Bool {
        if response.expectedContentLength > limit {
            return true
        }
        guard downloadFile != nil,
              let length = response.value(forHTTPHeaderField: "Content-Length")?.trimmingCharacters(in: .whitespaces),
              !length.isEmpty, length.utf8.allSatisfy({ (48 ... 57).contains($0) })
        else { return false }
        return (UInt64(length) ?? .max) > UInt64(limit)
    }

    private func stop(_ completed: Result<(Data, HTTPURLResponse), Error>? = nil) {
        lock.lock()
        guard result == nil else {
            lock.unlock()
            return
        }
        let running = task
        if let completed {
            result = completed
        } else if !(running is URLSessionUploadTask) {
            result = .failure(CancellationError())
        }
        if result != nil {
            bytes = Data()
        }
        lock.unlock()
        // Wait for native completion so callers cannot remove an upload file while it is in use.
        running?.cancel()
    }
}
