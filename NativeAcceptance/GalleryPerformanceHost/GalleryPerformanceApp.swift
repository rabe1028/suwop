import Combine
import CSuwop
import Darwin
import QuartzCore
import SuwopShell
import SwiftUI

@main @MainActor struct GalleryPerformanceApp: App {
    @StateObject private var fixture: GalleryPerformanceFixture

    init() {
        let launch = try? GalleryMark()
        _fixture = StateObject(wrappedValue: GalleryPerformanceFixture(launch: launch))
    }

    var body: some Scene {
        WindowGroup {
            VStack(spacing: 0) {
                if let model = fixture.model {
                    GalleryView(model: model)
                } else {
                    ProgressView()
                }
                HStack {
                    Text(fixture.state).accessibilityIdentifier("galleryPerformanceState")
                    Button("Save measurements") { Task { await fixture.finish() } }
                        .accessibilityIdentifier("galleryPerformanceFinish")
                        .disabled(fixture.state != "ready")
                }.font(.caption)
            }
            .environment(\.dynamicTypeSize, .large)
            .task { await fixture.start() }
        }
    }
}

@MainActor private final class GalleryPerformanceFixture: ObservableObject {
    @Published private(set) var model: LibraryModel?
    @Published private(set) var state = "preparing"
    private var scan: GalleryPerformanceScan?
    private var publication: AnyCancellable?
    private var report = AppMeasurement()
    private var reportDirectory: URL?
    private let display = DisplayCallbackProbe()

    private let footprint = Footprint()
    private var sampler: Task<Void, Never>?
    private var favoriteAsset: StoredAsset?
    private var persists = 0

    init(launch: GalleryMark?) {
        report.marks["launch"] = launch
        sampler = footprint.monitor()
    }

    private func runCatalogBench(size: String) async -> Never {
        state = "measuring"
        await Task.detached {
            guard let result = size.withCString({ suwop_call(0, 246, $0) }) else { exit(1) }
            let reply = String(cString: result)
            suwop_free(result)
            FileHandle.standardOutput.write(Data("SUWOP_RESULT=\(reply)\n".utf8))
        }.value
        exit(0)
    }

    func start() async {
        guard model == nil, state == "preparing" else { return }
        do {
            let environment = ProcessInfo.processInfo.environment
            if let size = environment["SUWOP_CATALOG_BENCH"] {
                await runCatalogBench(size: size)
            }
            guard let count = Int(environment["SUWOP_BENCH_PHOTOS"] ?? ""), [10000, 100_000].contains(count),
                  let documents = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
            else { throw SuwopError("Expected a 10,000- or 100,000-photo benchmark") }
            let scenario = environment["SUWOP_BENCH_SCENARIO"] ?? "ui"
            UIApplication.shared.isIdleTimerDisabled = true
            report.scenario = scenario
            let run = environment["SUWOP_BENCH_RUN"] ?? "GalleryPerformance-\(count)"
            report.run = run
            let root = documents.appendingPathComponent(run)
            let directory = scenario == "ui" ? root : root.appendingPathComponent(scenario)
            let store = root.appendingPathComponent("Shell")
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            reportDirectory = directory
            if environment["SUWOP_BENCH_IMPORT"] == "1" {
                try FileManager.default.createDirectory(at: store, withIntermediateDirectories: true)
                try FileManager.default.moveItem(
                    at: documents.appendingPathComponent(run + ".sqlite3"),
                    to: store.appendingPathComponent("catalog.sqlite3")
                )
            }
            guard setenv("SUWOP_PERFORMANCE_TRACE", directory.appendingPathComponent("trace.json").path, 1) == 0
            else { throw SuwopError("Could not set the trace path") }

            report.requestedPhotos = count
            report.fixtureStart = ProcessInfo.processInfo.systemUptime
            let rasters = GalleryPerformanceRasters()
            if scenario == "ui" || scenario == "scan" {
                scan = try await Task.detached {
                    try autoreleasepool { try GalleryPerformanceScan(count: count) }
                }.value
            }
            report.fixtureEnd = ProcessInfo.processInfo.systemUptime
            report.scenarioStart = ProcessInfo.processInfo.systemUptime
            PerformanceTrace.startMonitoring()
            display.start()

            let library = try makeLibrary(store, rasters)
            library.configureImageCaches()
            publication = library.$view.sink { [weak self] in self?.observePublication($0) }
            state = "refreshing"
            model = library
            report.marks["initialize"] = try GalleryMark()
            library.send(["type": .string("initialize"), "scope": .string(GalleryPerformanceScan.scope)])
            await library.untilSettled()
            guard library.errorMessage == nil else { throw SuwopError("Initialization failed") }
            report.marks["refresh"] = try GalleryMark()
            library.refresh()
            await library.untilSettled()
            guard library.errorMessage == nil, library.visiblePhotos.count == count, scan == nil else {
                throw SuwopError("Catalog did not settle")
            }
            report.catalogSettled = ProcessInfo.processInfo.systemUptime
            report.marks["settled"] = try GalleryMark()
            if scenario != "ui" {
                try await drive(library)
                state = "ready"
                await finish()
            } else {
                state = "ready"
            }
        } catch { fail(error) }
    }

    private func makeLibrary(_ store: URL, _ rasters: GalleryPerformanceRasters) throws -> LibraryModel {
        let shell = try AppleShell(root: store)
        return try LibraryModel(
            runtime: RustRuntime(),
            shell: shell,
            initialAppleAuthorization: .authorized,
            thumbnailEffect: { key, preview in
                guard key.provider == .apple
                else { throw SuwopError("Unexpected image source") }
                return preview ? rasters.preview : rasters.thumbnail
            },
            executeEffect: { [weak self] operation, context in
                guard let self else { throw CancellationError() }
                return try await execute(operation, shell: shell, context: context)
            }
        )
    }

    private func fail(_ error: Error) {
        sampler?.cancel()
        state = "Failed: \(error.userFacingMessage)"
        guard let reportDirectory else { return }
        try? Data("{}".utf8).write(to: reportDirectory.appendingPathComponent("app.json"), options: .atomic)
    }

    private func drive(_ library: LibraryModel) async throws {
        while GalleryTiles.first == nil {
            try await Task.sleep(for: .milliseconds(16))
        }
        report.marks["firstTiles"] = GalleryTiles.first
        if report.scenario == "S2" || report.scenario == "S4" {
            report.setup = try CoreBridge().callDecoded(UInt32.max, as: GalleryCounters.self)
        }
        switch report.scenario {
        case "S2":
            guard let last = library.visiblePhotos.last else { throw SuwopError("Empty grid") }
            report.marks["scrollStart"] = try GalleryMark()
            try await GalleryTiles.scroll(to: last.id)
            report.marks["scrollEnd"] = try GalleryMark()
        case "S4":
            guard let photo = library.visiblePhotos.first, let asset = photo.assets.first else {
                throw SuwopError("Empty grid")
            }
            let previous = persists
            favoriteAsset = asset
            report.marks["favoriteStart"] = try GalleryMark()
            library.favorite([photo], value: !asset.isFavorite)
            await library.untilSettled()
            guard library.errorMessage == nil, persists > previous, favoriteAsset == nil,
                  library.visiblePhotos.first(where: { $0.id == photo.id })?.isFavorite == !asset.isFavorite
            else { throw SuwopError("Favorite did not persist") }
            report.marks["favoriteEnd"] = try GalleryMark()
        case "scan", "S1": break
        default: throw SuwopError("Unknown scenario")
        }
    }

    private func execute(
        _ operation: ShellOperation, shell: AppleShell, context: ContentPresentationContext
    ) async throws -> JSONValue {
        let data = operation.data ?? .null
        switch operation.type {
        case "readState", "persist":
            if report.scenario == "ui" {
                return .null
            }
            let value = try await shell.execute(operation, context: context)
            if operation.type == "readState" {
                if report.scenario != "scan" {
                    scan = try GalleryPerformanceScan(saved: value, count: report.requestedPhotos)
                }
                report.marks["read"] = try GalleryMark()
            } else {
                persists += 1
                report.marks["persist"] = try GalleryMark()
            }
            return value
        case "appleFavorite":
            guard var asset = favoriteAsset else { throw SuwopError("Unexpected favorite") }
            favoriteAsset = nil
            asset.isFavorite = try data["value"].decode(Bool.self)
            return try .from([asset])
        case "appleScan":
            guard let scan else { throw SuwopError("Unexpected repeat scan") }
            if case .number = (operation.data ?? .null)["previewLimit"] {
                return scan.preview
            }
            report.marks["fullScan"] = try GalleryMark()
            self.scan = nil
            return scan.full
        default: throw SuwopError("Unexpected benchmark effect")
        }
    }

    private func observePublication(_ view: ViewModel?) {
        guard let view, !view.browser.photoIDs.isEmpty else { return }
        let now = ProcessInfo.processInfo.systemUptime
        if report.firstPublished == nil {
            report.firstPublished = now
            report.firstPublishedPhotos = view.browser.photoIDs.count
        }
        if report.fullPublished == nil, view.browser.photoIDs.count == report.requestedPhotos {
            report.fullPublished = now
        }
    }

    func finish() async {
        guard let reportDirectory, state == "ready" else { return }
        state = "saving"
        do {
            sampler?.cancel()
            await sampler?.value
            report.marks["firstTiles"] = GalleryTiles.first
            report.marks["end"] = try GalleryMark()
            report.peakFootprint = try max(footprint.maximum(), report.marks.values.map(\.footprint).max() ?? 0)
            report.counters = try CoreBridge().callDecoded(UInt32.max, as: GalleryCounters.self)
            display.stop()
            report.frameProbeCapped = display.capped
            let finished = ProcessInfo.processInfo.systemUptime
            report.finished = finished
            var usage = rusage()
            // Darwin getrusage(2) documents ru_maxrss in bytes.
            guard getrusage(RUSAGE_SELF, &usage) == 0, usage.ru_maxrss > 0 else {
                throw SuwopError("Could not read the app process peak RSS")
            }
            report.peakResidentBytes = usage.ru_maxrss
            PerformanceTrace.measured(.galleryPerformanceEnd, start: finished, duration: 0)
            guard let export = PerformanceTrace.export() else { throw SuwopError("No trace export configured") }
            await export.value
            let data = try JSONEncoder().encode(report)
            try data.write(to: reportDirectory.appendingPathComponent("app.json"), options: .atomic)
            state = "done"
        } catch { fail(error) }
    }
}

private struct GalleryCounters: Codable {
    let calls: [String: [[Int]]]
    let commitMs: [Double]
}

private struct AppMeasurement: Encodable {
    let processID = ProcessInfo.processInfo.processIdentifier
    let operatingSystem = ProcessInfo.processInfo.operatingSystemVersionString
    var run = ""
    var scenario = ""
    var marks: [String: GalleryMark] = [:]
    var peakFootprint: UInt64 = 0
    var setup: GalleryCounters?
    var counters: GalleryCounters?
    var requestedPhotos = 0
    var fixtureStart: TimeInterval?
    var fixtureEnd: TimeInterval?
    var scenarioStart: TimeInterval?
    var firstPublished: TimeInterval?
    var firstPublishedPhotos: Int?
    var fullPublished: TimeInterval?
    var catalogSettled: TimeInterval?
    var finished: TimeInterval?
    var peakResidentBytes: Int?
    var frameProbeCapped = false
}

@MainActor private final class DisplayCallbackProbe: NSObject {
    private var link: CADisplayLink?
    private var previous: TimeInterval?
    private var count = 0
    private(set) var capped = false

    func start() {
        let link = CADisplayLink(target: self, selector: #selector(tick))
        self.link = link
        link.add(to: .main, forMode: .common)
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    @objc private func tick() {
        let now = ProcessInfo.processInfo.systemUptime
        defer { previous = now }
        guard let previous else { return }
        PerformanceTrace.measured(.displayCallbackInterval, start: previous, duration: now - previous)
        count += 1
        if count == 100_000 {
            capped = true
            stop()
        }
    }
}
