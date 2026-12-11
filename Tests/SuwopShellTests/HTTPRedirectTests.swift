import Foundation
import Network
import SuwopShell
import Testing

private enum Redirect: CaseIterable {
    case sameOrigin
    case differentPort
    case disabled
}

@Test(.timeLimit(.minutes(1)), arguments: Redirect.allCases)
private func httpRedirectsStayAtTheOriginalOrigin(redirect: Redirect) async throws {
    let destination = try redirectListener { _ in nil }
    defer { destination.listener.cancel() }
    let destinationURL = try await baseURL(destination.ports)
    let origin = try redirectListener { path in
        guard path == "/start" else { return nil }
        return redirect == .differentPort ? destinationURL + "/reply" : "/reply"
    }
    defer { origin.listener.cancel() }
    let originURL = try await baseURL(origin.ports)
    let url = try #require(URL(string: originURL + "/start"))
    var request = URLRequest(url: url)
    request.setValue("fixture-only", forHTTPHeaderField: "x-api-key")
    let configuration = URLSessionConfiguration.ephemeral
    configuration.timeoutIntervalForResource = 5
    let session = URLSession(configuration: configuration)
    defer { session.invalidateAndCancel() }

    let (bytes, response) = try await BoundedHTTPData.load(
        request, session: session, limit: 32, allowRedirects: redirect != .disabled
    )
    if redirect == .sameOrigin {
        #expect(response.statusCode == 200)
        #expect(response.url?.path == "/reply")
        #expect(bytes == Data("{}".utf8))
    } else {
        #expect(response.statusCode == 302)
        #expect(response.url == url)
        #expect(bytes.isEmpty)
    }
}

private typealias Ports = AsyncThrowingStream<NWEndpoint.Port, Error>

private func baseURL(_ ports: Ports) async throws -> String {
    var iterator = ports.makeAsyncIterator()
    let port = try #require(await iterator.next())
    return "http://127.0.0.1:\(port.rawValue)"
}

private func redirectListener(
    location: @escaping @Sendable (String) -> String?
) throws -> (listener: NWListener, ports: Ports) {
    let parameters = NWParameters.tcp
    parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
    let listener = try NWListener(using: parameters)
    let queue = DispatchQueue(label: "Suwop.HTTPRedirectTests")
    let (ports, bound) = Ports.makeStream()
    listener.stateUpdateHandler = { [weak listener] state in
        switch state {
        case .ready:
            if let port = listener?.port {
                bound.yield(port)
            }
            bound.finish()
        case let .failed(error): bound.finish(throwing: error)
        case .cancelled: bound.finish()
        default: break
        }
    }
    listener.newConnectionHandler = { connection in
        connection.start(queue: queue)
        respond(connection, location: location)
    }
    listener.start(queue: queue)
    return (listener, ports)
}

private func respond(
    _ connection: NWConnection,
    received: Data = Data(),
    location: @escaping @Sendable (String) -> String?
) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 8192) { bytes, _, complete, error in
        var request = received
        if let bytes {
            request.append(bytes)
        }
        guard error == nil, request.count <= 8192 else { connection.cancel()
            return
        }
        guard let end = request.range(of: Data("\r\n\r\n".utf8)) else {
            if complete {
                connection.cancel()
            } else {
                respond(connection, received: request, location: location)
            }
            return
        }
        let headers = String(bytes: request[..<end.lowerBound], encoding: .utf8) ?? ""
        let path = headers.split(separator: " ", maxSplits: 2).dropFirst().first.map(String.init) ?? ""
        let reply = if let target = location(path) {
            "HTTP/1.1 302 Found\r\nLocation: \(target)\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        } else {
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
        }
        connection.send(content: Data(reply.utf8), completion: .contentProcessed { _ in connection.cancel() })
    }
}
