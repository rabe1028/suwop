#if os(macOS)
    import Darwin
    import Foundation
    import Synchronization

    /// Process-local, opt-in diagnostics. Producers only mutate bounded, typed state.
    /// No arbitrary attributes, URLs, error text or catalog identifiers cross this API.
    public final class LocalTelemetry: Sendable {
        public enum Phase: String, Sendable, CaseIterable {
            case http, nativeEffect, resolve, snapshot, publish, refresh, mainActorDelay
            case previewImage, thumbnail, previewRequest, thumbnailRequest, imageAuthority
            case snapshotRuntime, snapshotBridge, snapshotDecode, snapshotPrepare, galleryPage
            case hint, lookup, download, checksum, fingerprint, revalidate, cleanup, localPage, cloudPage
        }

        public enum Event: String, Sendable {
            case downloadRejected
            case startup, selected, deselected, paused, finished, failed, cancelled, cleanupFailed, previewFailed
        }

        public enum Metric: String, Sendable {
            case hintHTTPStatus, hintAttempts, hintDeferred
            case visited, candidates, pending, receivedBytes, hintSteps, active, previewRequests, previewFailures
            case dropped, exportFailures, cleanupFailures, cpuSeconds, peakRSSBytes, freeBytes, catalogBytes,
                 temporaryBytes
        }

        struct Span: Sendable {
            let phase: Phase
            let trace: UUID
            let parent: UUID?
            var id = UUID()
            let end: Int64
            let duration: Int64
            let failed: Bool
        }

        struct Entry: Sendable {
            let event: Event
            let time = now
            let context: Span?
        }

        struct Batch: Sendable {
            var values: [Metric: Double] = [:]
            var maxima: [Phase: Double] = [:]
            var spans: [Span] = []
            var logs: [Entry] = []
            /// Never exported. Only used to stat the current private staging file.
            var staging: URL?

            mutating func record(_ span: Span) {
                maxima[span.phase] = max(maxima[span.phase] ?? 0, Double(span.duration) / 1e9)
                // Coalesce hot UI operations. Keep matching sub-spans together.
                guard span.phase == .hint || span.parent != nil || span.failed || span.duration >= 100_000_000 ||
                    !spans.contains(where: { $0.phase == span.phase }) else { return }
                guard spans.count < 256 else {
                    values[.dropped, default: 0] += 1
                    return
                }
                spans.append(span)
            }

            mutating func drain() -> Self {
                let result = self
                maxima = [:]
                spans = []
                logs = []
                return result
            }
        }

        @TaskLocal private static var current: Span?
        private let state = Mutex(Batch())
        private static var now: Int64 {
            Int64(Date().timeIntervalSince1970 * 1e9)
        }

        static let directory = URL.applicationSupportDirectory.appending(path: "Suwop")

        public static let shared: LocalTelemetry? = {
            guard Bundle.main.bundleIdentifier == "jp.rabe1028.suwop.mac",
                  FileManager.default.fileExists(atPath: directory.appending(path: "LocalOTel.enabled").path)
            else { return nil }
            let instance = LocalTelemetry()
            instance.log(.startup)
            Task.detached(priority: .utility) {
                let transport = LocalExporter()
                while !Task.isCancelled {
                    var batch = instance.state.withLock { $0.drain() }
                    batch.collect()
                    let failures = await transport.send(batch)
                    instance.add(.exportFailures, failures)
                    try? await Task.sleep(for: .seconds(10))
                }
            }
            return instance
        }()

        public func add(_ metric: Metric, _ amount: Int = 1) {
            state.withLock { $0.values[metric, default: 0] += Double(amount) }
        }

        public func gauge(_ metric: Metric, _ value: Int64) {
            state.withLock { $0.values[metric] = Double(value) }
        }

        static var downloadingHint: Bool {
            current?.phase == .download
        }

        public func staging(_ file: URL?) {
            state.withLock { $0.staging = file }
        }

        public func log(_ event: Event) {
            if event == .cleanupFailed {
                add(.cleanupFailures)
            }
            let entry = Entry(event: event, context: Self.current)
            state.withLock {
                guard $0.logs.count < 128 else {
                    $0.values[.dropped, default: 0] += 1
                    return
                }
                $0.logs.append(entry)
            }
        }

        public func record(_ phase: Phase, seconds: Double, failed: Bool = false) {
            let context = Self.current
            let span = Span(
                phase: phase,
                trace: context?.trace ?? UUID(),
                parent: context?.id,
                end: Self.now,
                duration: Int64(max(0, min(seconds, 1e9)) * 1e9),
                failed: failed
            )
            state.withLock { $0.record(span) }
        }

        /// A hint may outlive several export intervals. Task-local context keeps its
        /// children correlated without exposing the asset key or crossing workflows.
        public static func measure<Value: Sendable>(
            _ phase: Phase,
            isolation: isolated (any Actor)? = #isolation,
            _ body: () async throws -> Value
        ) async rethrows -> Value {
            guard let shared else { return try await body() }
            let start = ProcessInfo.processInfo.systemUptime
            let context = Span(
                phase: phase,
                trace: current?.trace ?? UUID(),
                parent: current?.id,
                end: now,
                duration: 0,
                failed: false
            )
            if phase == .hint {
                shared.add(.hintAttempts)
                shared.add(.active)
            }
            var failed = false
            defer {
                let elapsed = ProcessInfo.processInfo.systemUptime - start
                let span = Span(
                    phase: phase,
                    trace: context.trace,
                    parent: context.parent,
                    id: context.id,
                    end: now,
                    duration: Int64(max(0, elapsed) * 1e9),
                    failed: failed
                )
                shared.state.withLock {
                    $0.record(span)
                    if phase == .hint {
                        $0.values[.active, default: 0] -= 1
                    }
                }
            }
            return try await $current.withValue(context) {
                do { return try await body() } catch {
                    failed = !(error is CancellationError)
                    shared.log(failed ? .failed : .cancelled)
                    throw error
                }
            }
        }
    }

    extension LocalTelemetry.Batch {
        mutating func collect(root: URL = LocalTelemetry.directory) {
            var usage = rusage()
            if getrusage(RUSAGE_SELF, &usage) == 0 {
                values[.peakRSSBytes] = Double(usage.ru_maxrss)
                values[.cpuSeconds] = Double(usage.ru_utime.tv_sec + usage.ru_stime.tv_sec) +
                    Double(usage.ru_utime.tv_usec + usage.ru_stime.tv_usec) / 1e6
            }
            // Foundation caches resourceValues on long-lived URLs, including
            // a transfer's growing file. Query the filesystem on each tick.
            let files = FileManager.default
            let volume = try? files.attributesOfFileSystem(forPath: root.path)
            values[.freeBytes] = (volume?[.systemFreeSize] as? NSNumber)?.doubleValue
            func size(_ url: URL) -> Double {
                let attributes = try? files.attributesOfItem(atPath: url.path)
                return (attributes?[.size] as? NSNumber)?.doubleValue ?? 0
            }
            values[.catalogBytes] = size(root.appending(path: "catalog.sqlite3")) +
                size(root.appending(path: "catalog.sqlite3-wal"))
            values[.temporaryBytes] = staging.map(size) ?? 0
        }
    }
#endif
