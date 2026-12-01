import Foundation
import os
import SuwopShell
import Testing

struct BoundedHTTPDataTests {
    @Test(arguments: [false, true], [false, true])
    func boundedHTTPDataChecksDeliveredBytesBeforeDecode(upload: Bool, submitted: Bool) async throws {
        let session = responseSession()
        defer { session.invalidateAndCancel() }
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        if upload {
            try Data("upload".utf8).write(to: file)
        }
        defer {
            if upload {
                try? FileManager.default.removeItem(at: file)
            }
        }
        func load(_ path: String) async throws -> (Data, HTTPURLResponse) {
            let submission = NativeSubmissionMark()
            defer { #expect(submission.submitted == submitted) }
            let submit: (@Sendable (URLSessionTask) throws -> Void)? = submitted ? { @Sendable task in
                submission.resume(task)
            } : nil
            let url = try #require(URL(string: "https://example.invalid/\(path)"))
            var request = URLRequest(url: url)
            request.httpMethod = upload || submitted ? "POST" : "GET"
            return try await BoundedHTTPData.load(
                request, session: session, uploadFile: upload ? file : nil, limit: 2, submit: submit
            )
        }

        await #expect(throws: BoundedHTTPData.LimitExceeded.self) {
            let (bytes, _) = try await load("over")
            _ = try Wire.decoder().decode(JSONValue.self, from: bytes)
        }
        let (bytes, response) = try await load("exact")
        #expect(response.statusCode == 200)
        #expect(bytes.count == 2)
        guard case let .object(body) = try Wire.decoder().decode(JSONValue.self, from: bytes) else {
            Issue.record("Expected a JSON object")
            return
        }
        #expect(body.isEmpty)
    }

    @Test func boundedHTTPDataCanKeepASubmittedReplyWhenTheCallerIsCancelled() async throws {
        let session = responseSession()
        defer { session.invalidateAndCancel() }
        let url = try #require(URL(string: "https://example.invalid/exact"))
        let submission = NativeSubmissionMark()
        let (bytes, _) = try await Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await BoundedHTTPData.load(
                URLRequest(url: url),
                session: session,
                limit: 2,
                cancelOnCallerCancellation: false,
                submit: { submission.resume($0) }
            )
        }.value
        #expect(submission.submitted)
        #expect(bytes == Data("{}".utf8))
    }

    @Test(arguments: [false, true])
    func refusedSubmissionNeverStartsTheTask(upload: Bool) async throws {
        try await withUnstartedRequest(upload: upload) { request, session, file in
            await #expect(throws: Refused.self) {
                try await promptly {
                    _ = try await BoundedHTTPData.load(
                        request,
                        session: session,
                        uploadFile: file,
                        limit: 2,
                        submit: { task in
                            #expect(task.state == .suspended)
                            throw Refused()
                        }
                    )
                }
            }
        }
    }

    @Test(arguments: [false, true])
    func cancellationBeforeLoadNeverStartsTheTask(upload: Bool) async throws {
        try await withUnstartedRequest(upload: upload) { request, session, file in
            await #expect(throws: CancellationError.self) {
                try await promptly {
                    withUnsafeCurrentTask { $0?.cancel() }
                    _ = try await BoundedHTTPData.load(
                        request, session: session, uploadFile: file, limit: 2, cancelOnCallerCancellation: true
                    )
                }
            }
        }
    }

    @Test func oversizedDeclaredLengthFailsWithoutBodyBytes() async throws {
        let session = responseSession()
        defer { session.invalidateAndCancel() }
        let url = try #require(URL(string: "https://example.invalid/declared-over"))
        await #expect(throws: BoundedHTTPData.LimitExceeded.self) {
            try await promptly {
                _ = try await BoundedHTTPData.load(URLRequest(url: url), session: session, limit: 2)
            }
        }
    }
}

private struct Refused: Error {}
private struct TimedOut: Error {}

private func promptly(_ run: @escaping @Sendable () async throws -> Void) async throws {
    let (completed, signal) = AsyncThrowingStream<Void, Error>.makeStream()
    // Unstructured so a hung load cannot keep the timeout from returning.
    let worker = Task {
        do {
            try await run()
            signal.finish()
        } catch { signal.finish(throwing: error) }
    }
    let timer = Task {
        try await Task.sleep(for: .seconds(2))
        signal.finish(throwing: TimedOut())
    }
    defer {
        timer.cancel()
        worker.cancel()
    }
    var iterator = completed.makeAsyncIterator()
    _ = try await iterator.next()
}

private func withUnstartedRequest(
    upload: Bool,
    _ run: (URLRequest, URLSession, URL?) async -> Void
) async throws {
    let delegateQueue = OperationQueue()
    // An unstarted task must not wait for a native completion callback.
    delegateQueue.isSuspended = true
    let session = responseSession(delegateQueue: delegateQueue)
    defer {
        session.invalidateAndCancel()
        delegateQueue.isSuspended = false
    }
    let url = try #require(URL(string: "https://example.invalid/\(UUID())/unstarted"))
    var request = URLRequest(url: url)
    request.httpMethod = upload ? "POST" : "GET"
    let file = upload ? FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString) : nil
    if let file {
        try Data("upload".utf8).write(to: file)
    }
    defer {
        if let file {
            try? FileManager.default.removeItem(at: file)
        }
    }
    await run(request, session, file)
    #expect(!ChunkedResponseProtocol.startedUnsubmitted.withLock { $0.contains(url) })
}

private func responseSession(delegateQueue: OperationQueue? = nil) -> URLSession {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [ChunkedResponseProtocol.self]
    return URLSession(configuration: configuration, delegate: nil, delegateQueue: delegateQueue)
}

private final class ChunkedResponseProtocol: URLProtocol {
    static let startedUnsubmitted = OSAllocatedUnfairLock(initialState: Set<URL>())

    override static func canInit(with request: URLRequest) -> Bool {
        true
    }

    override static func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        guard let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        if url.lastPathComponent == "unstarted" {
            _ = Self.startedUnsubmitted.withLock { $0.insert(url) }
        }
        let headers = url.lastPathComponent == "declared-over" ? ["Content-Length": "3"] : nil
        guard let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: headers) else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        if headers != nil {
            client?.urlProtocolDidFinishLoading(self)
            return
        }
        client?.urlProtocol(self, didLoad: Data("{".utf8))
        client?.urlProtocol(self, didLoad: Data("}".utf8))
        if url.lastPathComponent == "over" {
            client?.urlProtocol(self, didLoad: Data(" ".utf8))
        }
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
