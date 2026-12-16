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
                if let window = fixture.window {
                    PerformancePhotoGrid(
                        window: window,
                        thumbnail: fixture.thumbnail,
                        favorite: fixture.favorite,
                        displayed: fixture.displayed
                    )
                } else if let model = fixture.model {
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
    @Published private(set) var window: PhotoWindow?
    private var reader: LibraryQuery?
    private let registry = WindowRegistry()
    private var cache: [String: UIImage] = [:]
    private var scan: GalleryPerformanceScan?
    private var report = AppMeasurement()
    private var reportDirectory: URL?
    private let display = DisplayCallbackProbe()

    private let footprint = Footprint()
    private var sampler: Task<Void, Never>?
    private var favoriteAsset: StoredAsset?

    init(launch: GalleryMark?) {
        report.marks["launch"] = launch
        sampler = footprint.monitor()
    }

    func start() async {
        guard model == nil, state == "preparing" else { return }
        do {
            let environment = ProcessInfo.processInfo.environment
            if let value = environment["SUWOP_QUERY_PROBE"], let count = Int(value) {
                state = "measuring"
                do {
                    try await LibraryQuery.probeQueries(count: count)
                    exit(0)
                } catch {
                    print(error.userFacingMessage)
                    exit(1)
                }
            }
            if let size = environment["SUWOP_CATALOG_BENCH"] {
                state = "measuring"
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
            if scenario == "windowS2" {
                try await windowScenario(directory, count: count)
                return
            }
            try await catalogScenario(store, count: count, scenario: scenario)
        } catch { fail(error) }
    }

    private func catalogScenario(_ store: URL, count: Int, scenario: String) async throws {
        let rasters = GalleryPerformanceRasters()
        if scenario == "ui" || scenario == "scan" || scenario == "scanS2" {
            scan = GalleryPerformanceScan(count: count)
        }
        report.fixtureEnd = ProcessInfo.processInfo.systemUptime
        report.scenarioStart = ProcessInfo.processInfo.systemUptime
        PerformanceTrace.startMonitoring(intervalMS: scenario == "ui" ? 250 : 16)
        display.start()

        let library = try makeLibrary(store, rasters)
        library.configureImageCaches()
        state = "refreshing"
        model = library
        report.marks["initialize"] = try GalleryMark()
        library.send(["type": .string("initialize"), "scope": .string(GalleryPerformanceScan.scope)])
        await library.untilSettled()
        guard library.errorMessage == nil else { throw SuwopError("Initialization failed") }
        report.marks["read"] = try GalleryMark()
        report.marks["refresh"] = try GalleryMark()
        library.refresh()
        if scenario == "scanS2" {
            try await scrollDuringScan(library)
        }
        if !library.settled {
            await library.untilSettled()
        }
        if scenario == "scan" {
            report.marks["persist"] = try GalleryMark()
        }
        for _ in 0 ..< 3000 {
            if library.gallery?.layout?.total == Int64(count) {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        recordPublication()
        guard library.errorMessage == nil, library.gallery?.layout?.total == Int64(count), scan == nil else {
            throw SuwopError("Catalog did not settle")
        }
        report.fullPublished = ProcessInfo.processInfo.systemUptime
        report.catalogSettled = ProcessInfo.processInfo.systemUptime
        report.marks["settled"] = try GalleryMark()
        if scenario != "ui" {
            if scenario != "scanS2" {
                try await drive(library)
            }
            state = "ready"
            await finish()
        } else {
            state = "ready"
        }
    }

    private func scrollDuringScan(_ library: LibraryModel) async throws {
        try await awaitFirstTiles()
        for _ in 0 ..< 1000 {
            if (library.gallery?.layout?.total ?? 0) >= 1024 || library.settled {
                break
            }
            try await Task.sleep(for: .milliseconds(16))
        }
        guard scan != nil else { throw SuwopError("Scan ended before scrolling") }
        report.marks["scrollStart"] = try GalleryMark()
        try await GalleryTiles.scroll(to: nil, waitForEnd: false)
        report.marks["scrollEnd"] = try GalleryMark()
    }

    private func recordPublication() {
        guard report.firstPublished == nil, let total = model?.gallery?.layout?.total, total > 0 else { return }
        report.firstPublished = ProcessInfo.processInfo.systemUptime
        report.firstPublishedPhotos = Int(total)
    }

    func thumbnail(_ preview: PreviewRef) -> Image? {
        cache[preview.cacheId].map { Image(uiImage: $0) }
    }

    func displayed(_ id: Int64, _ last: Bool) {
        GalleryTiles.appeared(String(id))
        if last {
            GalleryTiles.reachedEnd = true
        }
    }

    func favorite() {
        Task {
            do { try await flipFavorite() } catch { fail(error) }
        }
    }

    private func flipFavorite() async throws {
        guard let reader, let window, let tile = window.visibleTile else { throw SuwopError("Missing visible tile") }
        let before = window.rowsApplied
        report.marks["favoriteStart"] = try GalleryMark()
        try await registry.changed(reader.fixtureCommand(248, input: String(tile.id)))
        for _ in 0 ..< 300 {
            if window.rowsApplied > before, let updated = window.visibleTile {
                if updated.id == tile.id, updated.badges != tile.badges {
                    report.marks["favoriteEnd"] = try GalleryMark()
                    return
                }
            }
            try await Task.sleep(for: .milliseconds(10))
        }
        throw SuwopError("Favorite update missing")
    }

    private func windowScenario(_ directory: URL, count: Int) async throws {
        state = "seeding"
        let zone = TimeZone.current.identifier
        let query = try await LibraryQuery.seeded(directory, count: count)
        reader = query
        let image = GalleryPerformanceRasters().thumbnail
        let grid = PhotoWindow(
            query: query,
            request: GalleryLayout(grouping: .years, spec: BrowserOptions(
                filter: .all, query: "", sort: .newest, timeZone: zone
            )),
            precache: { [weak self] refs, add in
                for ref in refs {
                    self?.cache[ref.cacheId] = add ? image : nil
                }
            },
            measured: { [weak self] ms in self?.report.pageMs.append(ms) }
        )
        registry.register(grid)
        report.fixtureEnd = ProcessInfo.processInfo.systemUptime
        PerformanceTrace.startMonitoring(intervalMS: 16)
        display.start()
        report.marks["layoutStart"] = try GalleryMark()
        await grid.reload()
        report.marks["sections"] = try GalleryMark()
        guard grid.layout?.total == Int64(count) else { throw SuwopError("Incorrect gallery size") }
        window = grid
        for _ in 0 ..< 500 where GalleryTiles.first == nil {
            try await Task.sleep(for: .milliseconds(10))
        }
        guard GalleryTiles.first != nil else { throw SuwopError("Missing first tile") }
        report.setup = try CoreBridge.utility(UInt32.max, input: .null).decode(GalleryCounters.self)
        report.pageMs = []
        state = "scrolling"
        report.marks["scrollStart"] = try GalleryMark()
        try await GalleryTiles.scroll(to: nil)
        report.marks["scrollEnd"] = try GalleryMark()
        report.scrollPageMs = report.pageMs
        try await flipFavorite()
        report.rowsApplied = grid.rowsApplied
        state = "ready"
        await finish()
    }

    private func makeLibrary(_ store: URL, _ rasters: GalleryPerformanceRasters) throws -> LibraryModel {
        let shell = try AppleShell(root: store)
        return try LibraryModel(
            runtime: RustRuntime(root: store),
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
        let failure = reportDirectory.appendingPathComponent("app.json")
        try? JSONEncoder().encode(["error": state]).write(to: failure, options: .atomic)
    }

    private func awaitFirstTiles() async throws {
        for _ in 0 ..< 1800 {
            if GalleryTiles.first != nil {
                break
            }
            try await Task.sleep(for: .milliseconds(16))
        }
        guard GalleryTiles.first != nil else { throw SuwopError("First tiles unavailable") }
        report.marks["firstTiles"] = GalleryTiles.first
    }

    private func drive(_ library: LibraryModel) async throws {
        try await awaitFirstTiles()
        if report.scenario == "S2" || report.scenario == "S4" {
            report.setup = try CoreBridge.utility(UInt32.max, input: .null).decode(GalleryCounters.self)
        }
        switch report.scenario {
        case "S2":
            report.marks["scrollStart"] = try GalleryMark()
            try await GalleryTiles.scroll(to: nil)
            report.marks["scrollEnd"] = try GalleryMark()
        case "S4":
            guard let query = library.query,
                  let tile = library.gallery?.visibleTile else { throw SuwopError("Empty grid") }
            let row = try await query.photoDetail(.init(id: tile.id))
            guard let asset = row.members.first else { throw SuwopError("Missing favorite source") }
            favoriteAsset = asset
            let previous = library.catalogSeq
            report.marks["favoriteStart"] = try GalleryMark()
            library.favorite(row, value: !asset.isFavorite)
            await library.untilSettled()
            for _ in 0 ..< 300 where library.gallery?.visibleTile?.badges == tile.badges {
                try await Task.sleep(for: .milliseconds(10))
            }
            guard library.errorMessage == nil, library.catalogSeq > previous, favoriteAsset == nil,
                  let updated = library.gallery?.visibleTile, updated.id == tile.id, updated.badges != tile.badges,
                  try await query.assetRecord(.init(key: asset.key)).asset?.isFavorite == !asset.isFavorite
            else { throw SuwopError("Favorite did not persist") }
            report.marks["persist"] = try GalleryMark()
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
        case "appleChanges":
            guard scan == nil, data["scope"].string == GalleryPerformanceScan.scope,
                  data["since"].string == GalleryPerformanceScan.token(report.requestedPhotos)
            else { throw SuwopError("Expected the generated catalog's change token") }
            report.marks["unchanged"] = try GalleryMark()
            return .object(["type": .string("unchanged")])
        case "appleFavorite":
            guard var asset = favoriteAsset else { throw SuwopError("Unexpected favorite") }
            favoriteAsset = nil
            asset.isFavorite = try data["value"].decode(Bool.self)
            return try .from([asset])
        case "appleScanOpen", "appleScanNext":
            let first = operation.type == "appleScanOpen"
            if first {
                report.marks["fullScan"] = try GalleryMark()
            } else {
                // The previous page's publication completes before the next native effect.
                recordPublication()
            }
            guard let page = try await scan?.page(first: first, limit: data["limit"].decode(Int.self)) else {
                throw SuwopError("Unexpected repeat scan")
            }
            if first, case .null = page["scan"] {
                scan = nil
            }
            return page
        case "appleScanClose":
            report.marks["scanClose"] = try GalleryMark()
            scan = nil
            return .null
        default: throw SuwopError("Unexpected benchmark effect")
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
            report.counters = try CoreBridge.utility(UInt32.max, input: .null).decode(GalleryCounters.self)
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
    var pageMs: [Double] = []
    var scrollPageMs: [Double] = []
    var rowsApplied = 0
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
