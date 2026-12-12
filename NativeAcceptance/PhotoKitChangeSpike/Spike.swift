import Photos
import SwiftUI

struct Report: Encodable {
    let mode: String
    let system = ProcessInfo.processInfo.operatingSystemVersionString
    let access = authorization()
    var initialAccess: String?
    var memory: Memory?
    var script: Script?
    var manual: Observation?
    var error: String?
}

@main
struct Spike: App {
    @StateObject private var session = Session()

    var body: some Scene {
        WindowGroup {
            VStack {
                Text(session.message)
                if session.window != nil {
                    Button("Report") { session.finish() }
                }
            }
            .padding()
            .task { await session.start() }
        }
    }
}

@MainActor
private final class Session: ObservableObject {
    @Published var message = "Requesting access"
    @Published var window: Window?
    private var initialAccess = authorization()
    private var started = false
    private let signals = Signals()
    private let mode = ProcessInfo.processInfo.environment["SPIKE_MODE"] ?? "manual"

    func finish() {
        guard let window else { return }
        self.window = nil
        var report = Report(mode: mode)
        report.initialAccess = initialAccess
        report.manual = Observation(mode, window, signals)
        save(report)
    }

    func start() async {
        guard !started else { return }
        started = true
        let status = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        var report = Report(mode: mode)
        guard status == .authorized || status == .limited else {
            report.error = "access"
            save(report)
            return
        }
        message = "Measuring"
        switch mode {
        case "memory", "control":
            do {
                report.memory = try await Task.detached { [mode] in try Memory(control: mode == "control") }.value
            } catch { report.error = failure(error) }
        case "scripted":
            PHPhotoLibrary.shared().register(signals)
            report.script = await Task.detached { [signals] in await Fixture(signals).run() }.value
        default:
            PHPhotoLibrary.shared().register(signals)
            initialAccess = authorization()
            window = Window()
            message = "Make one change in Photos, then return."
            return
        }
        save(report)
    }

    private func save(_ report: Report) {
        if mode == "scripted" || mode.hasPrefix("manual") {
            PHPhotoLibrary.shared().unregisterPersistentChangesObserver(signals)
        }
        let run = ProcessInfo.processInfo.environment["SPIKE_RUN"].flatMap(UUID.init(uuidString:)) ?? UUID()
        do {
            let encoder = JSONEncoder()
            encoder.dateEncodingStrategy = .iso8601
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(report).write(
                to: URL.documentsDirectory.appending(path: "\(run).json"),
                options: .atomic
            )
            message = "Report saved"
        } catch { message = "Report unavailable" }
    }
}
