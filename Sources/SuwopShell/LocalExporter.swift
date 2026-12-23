#if os(macOS)
    import Foundation

    /// Small OTLP/HTTP JSON encoder for the three local signals. The collector
    /// accepts only loopback traffic. Nothing is spooled when it is unavailable.
    final class LocalExporter: NSObject, URLSessionTaskDelegate {
        private let session: URLSession
        override init() {
            let config = URLSessionConfiguration.ephemeral
            config.connectionProxyDictionary = [:]
            config.urlCache = nil
            config.httpCookieStorage = nil
            config.urlCredentialStorage = nil
            config.timeoutIntervalForResource = 2
            session = URLSession(configuration: config)
            super.init()
        }

        func urlSession(
            _ session: URLSession,
            task: URLSessionTask,
            willPerformHTTPRedirection response: HTTPURLResponse,
            newRequest request: URLRequest,
            completionHandler: @escaping @Sendable (URLRequest?) -> Void
        ) {
            completionHandler(nil)
        }

        func send(_ batch: LocalTelemetry.Batch) async -> Int {
            var failures = 0
            for signal in Signal.allCases {
                do {
                    guard let data = try signal.encode(batch),
                          let url = URL(string: "http://127.0.0.1:14318/v1/" + signal.rawValue) else { continue }
                    var request = URLRequest(url: url)
                    request.httpMethod = "POST"
                    request.httpBody = data
                    request.setValue("application/json", forHTTPHeaderField: "Content-Type")
                    let (bytes, response) = try await session.bytes(for: request, delegate: self)
                    defer { bytes.task.cancel() }
                    if (response as? HTTPURLResponse)?.statusCode != 200 {
                        failures += 1
                    }
                } catch { failures += 1 }
            }
            return failures
        }

        private typealias Object = [String: Any]
        enum Signal: String, CaseIterable {
            case metrics, traces, logs

            private func metric(_ name: String, _ value: Double, _ time: String) -> Object {
                ["name": "suwop." + name, "gauge": ["dataPoints": [["timeUnixNano": time, "asDouble": value]]]]
            }

            private func trace(_ span: LocalTelemetry.Span) -> Object {
                var result: Object = [
                    "name": span.phase.rawValue, "kind": 1, "traceId": hex(span.trace), "spanId": id(span.id),
                    "startTimeUnixNano": String(span.end - span.duration), "endTimeUnixNano": String(span.end),
                    "status": ["code": span.failed ? 2 : 0],
                ]
                if let parent = span.parent {
                    result["parentSpanId"] = id(parent)
                }
                return result
            }

            private func hex(_ uuid: UUID) -> String {
                uuid.uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            }

            private func id(_ uuid: UUID) -> String {
                String(hex(uuid).suffix(16))
            }

            private func log(_ entry: LocalTelemetry.Entry) -> Object {
                let failure = [.failed, .previewFailed, .cleanupFailed].contains(entry.event)
                var result: Object = [
                    "timeUnixNano": String(entry.time), "severityNumber": failure ? 17 : 9,
                    "body": ["stringValue": entry.event.rawValue],
                ]
                if let span = entry.context {
                    result["traceId"] = hex(span.trace)
                    result["spanId"] = id(span.id)
                }
                return result
            }

            func encode(_ batch: LocalTelemetry.Batch) throws -> Data? {
                let attributes: [Object] = [
                    ["key": "service.name", "value": ["stringValue": "suwop"]],
                    ["key": "process.pid", "value": ["intValue": String(ProcessInfo.processInfo.processIdentifier)]],
                ]
                let resource: Object = ["attributes": attributes]
                let key: String
                let items: [Object]
                switch self {
                case .metrics:
                    key = "metrics"
                    let time = String(Int64(Date().timeIntervalSince1970 * 1e9))
                    items = batch.values.map { metric($0.key.rawValue, $0.value, time) } +
                        batch.maxima.map { metric("maxSeconds." + $0.key.rawValue, $0.value, time) }
                case .traces:
                    key = "spans"
                    items = batch.spans.map(trace)
                case .logs:
                    key = "logRecords"
                    items = batch.logs.map(log)
                }
                guard !items.isEmpty else { return nil }
                let suffix = self == .traces ? "Spans" : rawValue.capitalized
                let scope: Object = ["scope": ["name": "suwop.mac"], key: items]
                let payload: Object = ["resource": resource, "scope" + suffix: [scope]]
                return try JSONSerialization.data(withJSONObject: ["resource" + suffix: [payload]])
            }
        }
    }
#endif
