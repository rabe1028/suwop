#if os(macOS)
    import Foundation
    @testable import SuwopShell
    import Testing

    struct LocalTelemetryTests {
        @Test func boundedBatchAndSignalCorrelation() throws {
            typealias Telemetry = LocalTelemetry
            var batch = Telemetry.Batch()
            batch.staging = URL(filePath: "/private/never-export-this-file.jpg")
            let trace = UUID()
            let parent = Telemetry.Span(
                phase: .hint, trace: trace, parent: nil, end: 200, duration: 120, failed: false
            )
            let child = Telemetry.Span(
                phase: .download, trace: trace, parent: parent.id, end: 180, duration: 90, failed: true
            )
            batch.record(parent)
            for _ in 0 ..< 300 {
                batch.record(child)
            }
            batch.logs.append(.init(event: .failed, context: child))
            let snapshot = batch.drain()
            #expect(snapshot.spans.count == 256)
            #expect(batch.values[.dropped] == 45)
            #expect(batch.spans.isEmpty && batch.maxima.isEmpty && batch.logs.isEmpty)
            for signal in LocalExporter.Signal.allCases {
                let data = try #require(try signal.encode(snapshot))
                let output = try #require(String(data: data, encoding: .utf8))
                #expect(!output.contains("never-export"))
                let body = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
                let suffix = switch signal {
                case .traces: "Spans"
                case .metrics: "Metrics"
                case .logs: "Logs"
                }
                let resource = try #require((body["resource" + suffix] as? [[String: Any]])?.first)
                #expect(resource["scope" + suffix] != nil)
                if signal != .metrics {
                    #expect(output.contains(trace.uuidString.replacingOccurrences(of: "-", with: "").lowercased()))
                    #expect(output
                        .contains(String(child.id.uuidString.replacingOccurrences(of: "-", with: "").lowercased()
                                .suffix(16))))
                }
            }
            #expect(try LocalExporter.Signal.traces.encode(batch) == nil)
            #expect(try LocalExporter.Signal.logs.encode(batch) == nil)
        }

        @Test func diskGaugesIgnoreCachedResourceValues() throws {
            let files = FileManager.default
            var root = files.temporaryDirectory.appending(path: UUID().uuidString)
            try files.createDirectory(at: root, withIntermediateDirectories: false)
            defer { try? files.removeItem(at: root) }
            root.setTemporaryResourceValue(1, forKey: .volumeAvailableCapacityKey)
            let file = root.appending(path: "growing")
            try Data([1]).write(to: file)
            var batch = LocalTelemetry.Batch()
            batch.staging = file
            batch.collect(root: root)
            #expect((batch.values[.freeBytes] ?? 0) > 1)
            #expect(batch.values[.temporaryBytes] == 1)
            try Data([1, 2, 3]).write(to: file)
            batch.collect(root: root)
            #expect(batch.values[.temporaryBytes] == 3)
            try files.removeItem(at: file)
            batch.collect(root: root)
            #expect(batch.values[.temporaryBytes] == 0)
        }

        @Test func disabledDiagnosticsPreserveResultsAndErrors() async throws {
            #expect(LocalTelemetry.shared == nil)
            let value = await LocalTelemetry.measure(.lookup) { 42 }
            #expect(value == 42)
            await #expect(throws: CancellationError.self) {
                try await LocalTelemetry.measure(.hint) { () -> Int in throw CancellationError() }
            }
        }
    }
#endif
