import Foundation
import SuwopShell

actor HTTPExecutor {
    private static let replyByteLimit = 256 << 20
    private let uploadDirectory: URL
    init(uploadDirectory: URL = FileManager.default.temporaryDirectory) {
        self.uploadDirectory = uploadDirectory
    }

    /// Avoid initializing networking while opening the local gallery.
    private lazy var session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpMaximumConnectionsPerHost = 32
        config.urlCache = nil
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.timeoutIntervalForRequest = 60
        config.timeoutIntervalForResource = 3600
        return URLSession(configuration: config)
    }()

    func execute(_ operation: HttpRequest, submission: NativeSubmissionPermit? = nil) async throws -> HttpResponse {
        if submission != nil {
            guard operation.downloadPath == nil else { throw CancellationError() }
        }
        var request = try urlRequest(operation)
        if let path = operation.downloadPath {
            guard let limit = operation.downloadByteLimit else {
                throw SuwopError("HTTP ダウンロードのサイズ上限がありません。")
            }
            let response = try await BoundedHTTPData.download(
                request, session: session, to: URL(fileURLWithPath: path), limit: limit
            )
            return HttpResponse(body: .null, path: path, status: Int64(response.statusCode))
        }
        let multipart: URL?
        if operation.files.isEmpty {
            multipart = nil
        } else {
            let boundary = "Suwop-\(UUID().uuidString)"
            request.setValue("multipart/form-data; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
            multipart = try Multipart.make(operation, boundary: boundary, directory: uploadDirectory)
        }
        defer {
            if let multipart {
                try? FileManager.default.removeItem(at: multipart)
            }
        }
        let bytes: Data
        let response: HTTPURLResponse
        do {
            (bytes, response) = try await BoundedHTTPData.load(
                request,
                session: session,
                uploadFile: multipart,
                limit: Self.replyByteLimit,
                // A submitted data request must keep its reply even if the caller's scene closes.
                cancelOnCallerCancellation: submission == nil || multipart != nil,
                submit: { task in
                    if let submission {
                        try submission.submit { task.resume() }
                    } else {
                        task.resume()
                    }
                }
            )
        } catch is BoundedHTTPData.LimitExceeded where submission != nil {
            throw URLError(.networkConnectionLost)
        }
        let status = response.statusCode
        let body = try responseBody(bytes, status: status, asText: operation.jsonTextResponse == true)
        return HttpResponse(body: body, path: nil, status: Int64(status))
    }

    private func responseBody(_ bytes: Data, status: Int, asText: Bool) throws -> JSONValue {
        guard (200 ..< 300).contains(status), !bytes.isEmpty else { return .null }
        guard asText else { return try Wire.decoder().decode(JSONValue.self, from: bytes) }
        guard let text = String(data: bytes, encoding: .utf8) else {
            throw SuwopError("HTTP 応答の文字コードが不正です。")
        }
        return .string(text)
    }

    func thumbnail(_ operation: HttpRequest) async throws -> Data {
        do {
            let (bytes, response) = try await BoundedHTTPData.load(
                urlRequest(operation),
                session: session,
                limit: 8 << 20
            )
            let status = try statusCode(response)
            guard (200 ..< 300).contains(status) else { throw PreviewLoadError.http(status) }
            return bytes
        } catch let error as URLError {
            if error.code == .cancelled {
                throw CancellationError()
            }
            throw PreviewLoadError.network(error.code)
        }
    }

    func previewRange(
        _ plan: EmbeddedPreviewRead,
        matching prior: HTTPURLResponse? = nil
    ) async throws -> (Data, HTTPURLResponse) {
        try Task.checkCancellation()
        let (data, response) = try await BoundedHTTPData.load(
            urlRequest(plan.request),
            session: session,
            limit: plan.length,
            allowRedirects: false
        )
        guard response.statusCode == 206 else { throw PreviewLoadError.http(response.statusCode) }
        try EmbeddedPreview.validate(data, response: response, offset: plan.offset, length: plan.length, prior: prior)
        return (data, response)
    }

    private func urlRequest(_ operation: HttpRequest) throws -> URLRequest {
        guard let url = URL(string: operation.url) else { throw SuwopError("HTTP 要求の URL が不正です。") }
        var request = URLRequest(url: url)
        request.httpMethod = operation.method
        for (key, value) in operation.headers {
            request.setValue(value, forHTTPHeaderField: key)
        }
        if case .null = operation.body {
            return request
        } else {
            let body = operation.body
            request.httpBody = try Wire.encoder().encode(body)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        return request
    }

    private func statusCode(_ response: URLResponse) throws -> Int {
        guard let response = response as? HTTPURLResponse else { throw SuwopError("HTTP 応答ではありません。") }
        return response.statusCode
    }
}

private enum Multipart {
    static func make(_ operation: HttpRequest, boundary: String, directory: URL) throws -> URL {
        let url = directory.appendingPathComponent("suwop-upload-\(UUID().uuidString)")
        guard FileManager.default.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o600])
        else {
            throw SuwopError("転送用ファイルを作成できません。")
        }
        do {
            let output = try FileHandle(forWritingTo: url)
            defer { try? output.close() }
            func write(_ text: String) throws {
                try output.write(contentsOf: Data(text.utf8))
            }
            for (key, value) in operation.fields.sorted(by: { $0.key < $1.key }) {
                let key = try quotedParameter(key)
                try write("--\(boundary)\r\nContent-Disposition: form-data; name=\"\(key)\"\r\n\r\n\(value)\r\n")
            }
            for file in operation.files {
                let field = try quotedParameter(file.field)
                let filename = try quotedParameter(file.filename)
                let disposition = "Content-Disposition: form-data; name=\"\(field)\"; filename=\"\(filename)\""
                try write("--\(boundary)\r\n\(disposition)\r\nContent-Type: application/octet-stream\r\n\r\n")
                let input = try FileHandle(forReadingFrom: URL(fileURLWithPath: file.path))
                defer { try? input.close() }
                while let chunk = try input.read(upToCount: 1_048_576), !chunk.isEmpty {
                    try Task.checkCancellation()
                    try output.write(contentsOf: chunk)
                }
                try write("\r\n")
            }
            try write("--\(boundary)--\r\n")
            return url
        } catch { try? FileManager.default.removeItem(at: url)
            throw error
        }
    }

    /// MIME quoted-string parameters preserve literal quotes/backslashes and
    /// cannot introduce additional header lines. Body field values stay data.
    private static func quotedParameter(_ value: String) throws -> String {
        guard !value.isEmpty,
              !value.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
        else {
            throw SuwopError("multipartの項目名とファイル名に制御文字は使用できません。")
        }
        return value.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
    }
}
