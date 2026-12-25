import Foundation
import SuwopShell
import SwiftUI

/// This option is intentionally process-local. A checkpoint on disk cannot opt the next launch in.
enum ScopedCloudLaunch {
    static let session = UUID().uuidString
    static let through: Int? = {
        #if os(macOS)
            let flag = "--suwop-recheck-icloud-through="
            let values = CommandLine.arguments.filter { $0.hasPrefix(flag) }
            guard values.count == 1, let option = values.first,
                  let value = Int(option.dropFirst(flag.count)), value > 0,
                  value <= 9_007_199_254_740_991 else { return nil }
            return value
        #else
            return nil
        #endif
    }()
}

/// One worker per library, regardless of window count. The foreground lanes
/// always preempt PhotoKit reads and never wait for the next scheduling tick.
@Observable @MainActor final class AutomaticIndex {
    private let window = CloudIndexWindow()
    private var localPages = 0
    private(set) var status: String?

    private var transfers = Set<UUID>()

    func transfer(_ id: UUID, active: Bool, library: LibraryModel) {
        if active {
            transfers.insert(id)
        } else {
            transfers.remove(id)
        }
        schedule(library)
    }

    private var scenes = Set<String>()
    private var worker: Task<Void, Never>?
    private var network = false
    #if os(macOS)
        private(set) var hintLibrary: URL?
        private var finished: HintProgress?
        private var hintScope: String?
        private var untilStatus = 0

        func setHints(_ url: URL?, library: LibraryModel) {
            LocalTelemetry.shared?.log(url == nil ? .deselected : .selected)
            hintScope = url == nil ? nil : library.libraryInfo?.hintProgress?.scope
            untilStatus = 0
            hintLibrary = url
            finished = nil
            library.shell?.hintLibrary = url
            schedule(library)
        }

        private func hintStatus(_ progress: HintProgress) -> String {
            let phase = progress.finished ? "指紋の確認完了" : "指紋の確認中"
            let summary = "\(phase)・候補 \(progress.matched) / \(progress.visited) 件"
            return progress.deferred > 0 ? "\(summary)・原本取得を保留 \(progress.deferred) 件" : summary
        }

        private func hintStep(_ library: LibraryModel, url: URL) async throws -> Duration {
            guard let scope = hintScope, library.libraryInfo?.hintProgress?.scope == scope else {
                status = "接続先の変更により指紋の確認を休止中"
                return .seconds(30)
            }
            if let finished {
                status = hintStatus(finished)
                return .seconds(300)
            }
            guard let shell = library.shell, let runtime = library.runtime, library.canStartWork, !library.isBusy else {
                return .seconds(5)
            }
            return try await LocalTelemetry.measure(.hint) {
                try await self.runHint(library, shell: shell, runtime: runtime, url: url, scope: scope)
            }
        }

        private func runHint(
            _ library: LibraryModel,
            shell: AppleShell,
            runtime: RustRuntime,
            url: URL,
            scope: String
        ) async throws -> Duration {
            shell.hintLibrary = url
            let before = try await runtime.snapshot()
            try Task.checkCancellation()
            let requests = try await runtime.update(.object(["type": .string("appleHints"), "scope": .string(scope)]))
            try await library.resolveRequests(requests, context: shell.beginWorkflow(), publishing: false)
            try Task.checkCancellation()
            let after = try await runtime.snapshot()
            if after.catalogSeq != before.catalogSeq {
                LocalTelemetry.shared?.add(.hintSteps)
            }
            // A library summary includes per-scope totals. Sample progress without
            // recounting the library or reloading the gallery after every file.
            if !requests.isEmpty, after.catalogSeq != before.catalogSeq, untilStatus > 0 {
                untilStatus -= 1
                return .milliseconds(250)
            }
            untilStatus = 15
            guard let progress = try await after.query?.librarySummary().hintProgress, progress.scope == scope else {
                status = "指紋の確認にはImmichへの接続と写真のフルアクセスが必要です"
                return .seconds(30)
            }
            try Task.checkCancellation()
            LocalTelemetry.shared?.gauge(.hintDeferred, progress.deferred)
            LocalTelemetry.shared?.gauge(.visited, progress.visited)
            LocalTelemetry.shared?.gauge(.candidates, progress.matched)
            guard after.catalogSeq != before.catalogSeq else {
                LocalTelemetry.shared?.log(.paused)
                status = "指紋の確認を一時休止中（ライブラリ・接続・空き容量を確認してください）"
                return .seconds(60)
            }
            status = hintStatus(progress)
            if progress.finished {
                LocalTelemetry.shared?.log(.finished)
                finished = progress
                library.publish(after)
            }
            return .milliseconds(250)
        }
    #endif

    func scene(_ id: String, active: Bool, network: Bool, library: LibraryModel) {
        let wasActive = !scenes.isEmpty
        if active {
            scenes.insert(id)
        } else {
            scenes.remove(id)
        }
        let changed = self.network != network
        self.network = network
        if changed || wasActive != !scenes.isEmpty {
            schedule(library)
        }
    }

    func schedule(_ library: LibraryModel, afterObservation: Bool = false) {
        worker?.cancel()
        worker = nil
        status = nil
        guard transfers.isEmpty, !scenes.isEmpty, !library.hasLaneWork else { return }
        let priority: TaskPriority = ScopedCloudLaunch.through == nil ? .background : .utility
        worker = Task(priority: priority) { [weak self, weak library, network] in
            // Download notifications can interrupt the same page. Yield to
            // history, then re-read through the normal revision and grant checks.
            var delay = Duration.seconds(network && afterObservation ? 1 : 5)
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: delay)
                    guard let self, let library else { return }
                    let info = ProcessInfo.processInfo
                    guard !info.isLowPowerModeEnabled,
                          info.thermalState == .nominal || info.thermalState == .fair
                    else {
                        delay = .seconds(60)
                        continue
                    }
                    guard library.libraryInfo?.appleAccess == .full, library.pendingAppleCount > 0 else {
                        status = nil
                        delay = .seconds(300)
                        continue
                    }
                    #if os(macOS)
                        if let url = hintLibrary {
                            delay = try await hintStep(library, url: url)
                            continue
                        }
                    #endif
                    let pending = library.pendingAppleCount
                    delay = try await step(network: network || ScopedCloudLaunch.through != nil) { cloud in
                        #if os(macOS)
                            try await LocalTelemetry.measure(cloud ? .cloudPage : .localPage) {
                                try await library.indexNextPage(network: cloud)
                            }
                        #else
                            try await library.indexNextPage(network: cloud)
                        #endif
                    }
                    if pending != library.pendingAppleCount {
                        delay = max(.seconds(2), delay)
                    }
                } catch {
                    delay = .seconds(60)
                }
            }
        }
    }

    func step(
        network: Bool,
        capacity: @escaping @Sendable () -> CloudIndexBudget.Capacity = { CloudIndexBudget.capacity() },
        page: @escaping @MainActor @Sendable (Bool) async throws -> Bool
    ) async throws -> Duration {
        let blocked = network ? await window.hold(capacity: capacity()) : nil
        try Task.checkCancellation()
        // Give cloud work a turn during a long local sweep, but never let
        // cloud pressure or a batch boundary stall that sweep.
        let cloudTurn = network && blocked == nil && localPages >= 4
        if !cloudTurn {
            status = Self.label(blocked, local: true)
            if try await page(false) {
                localPages = min(localPages + 1, 4)
                // PhotoKit may have spent seconds just reporting a cache miss.
                return .milliseconds(500)
            }
        }
        localPages = 0
        try Task.checkCancellation()
        guard network, blocked == nil else {
            status = Self.label(blocked, local: false)
            return .seconds(network ? 60 : 300)
        }
        status = "iCloudの原本を照合中"
        let more = try await CloudIndexWindow.$current.withValue(window) {
            try await CloudIndexBudget.run(check: { capacity().permits(0) }, read: {
                try await page(true)
            })
        }
        let hold = await window.hold(capacity: capacity())
        let deferred = await window.deferred
        try Task.checkCancellation()
        if hold != nil || deferred || !more {
            status = Self.label(hold ?? (deferred ? .oversized : nil), local: false)
        }
        if cloudTurn {
            return .seconds(2)
        }
        if hold != nil {
            return .seconds(60)
        }
        return more ? .seconds(2) : .seconds(300)
    }

    static func label(_ hold: CloudIndexWindow.Hold?, local: Bool) -> String? {
        switch hold {
        case .space, .oversized:
            local ? "端末内を照合中（iCloudは空き容量待ち）" : "iCloudは空き容量待ち"
        case .cooldown:
            local ? "端末内を照合中（iCloudは一時休止）" : "iCloudの取得を一時休止中"
        case nil:
            local ? "端末内の原本を照合中" : nil
        }
    }
}

private extension LibraryModel {
    func indexNextPage(network: Bool) async throws -> Bool {
        try Task.checkCancellation()
        guard canStartWork, !isBusy, let runtime, libraryInfo?.appleAccess == .full,
              pendingAppleCount > 0 else { return false }
        let event: JSONValue = if network, let through = ScopedCloudLaunch.through {
            .object([
                "type": .string("scopedCloud"),
                "through": .number(Double(through)),
                "session": .string(ScopedCloudLaunch.session),
            ])
        } else {
            .object([
                "type": .string("autoIndex"),
                "network": .bool(network),
                "now": .number(Date().timeIntervalSince1970),
            ])
        }
        let requests = try await runtime.update(event)
        guard !requests.isEmpty else { return false }
        #if os(macOS)
            // Only a user-launched recovery page resists App Nap. Never hold the
            // activity over a cooldown or inhibit system sleep.
            let info = ProcessInfo.processInfo
            let activity = ScopedCloudLaunch.through.map { _ in
                info.beginActivity(
                    options: .userInitiatedAllowingIdleSystemSleep,
                    reason: "Suwop original verification"
                )
            }
            defer {
                if let activity {
                    info.endActivity(activity)
                }
            }
        #endif
        try await resolveRequests(requests, context: shell?.beginWorkflow(), publishing: false)
        let snapshot = try await runtime.snapshot()
        guard !isBusy else { return false }
        let advanced = snapshot.catalogSeq != catalogSeq
        if snapshot.view.error != view?.error {
            publish(snapshot)
        } else if advanced, let reader = snapshot.query {
            // Cloud-only checkpoints need no new gallery pages or thumbnails.
            let info = try await reader.librarySummary()
            if !isBusy, info.pendingAppleCount != pendingAppleCount {
                publish(snapshot)
            }
        }
        return advanced
    }
}

struct AutomaticIndexControls: View {
    let index: AutomaticIndex
    let pending: Int64
    @AppStorage("autoIndexApple") private var enabled = true
    @AppStorage("autoIndexCloud") private var network = false

    var body: some View {
        Toggle("Appleの原本を自動照合", isOn: $enabled)
        #if os(macOS)
            if index.hintLibrary != nil {
                Text("指紋の確認モード・iCloudの自動取得は停止中")
            } else if ScopedCloudLaunch.through != nil {
                Text("指定範囲の再照合にのみiCloudを使用（今回の起動中）")
            } else {
                cloudToggle
            }
        #else
            cloudToggle
        #endif
        if enabled, pending > 0, let status = index.status {
            Text("\(status)・未照合 \(pending) 件")
        }
    }

    private var cloudToggle: some View {
        Toggle("自動照合でiCloudからの取得を許可", isOn: $network)
            .disabled(!enabled)
    }
}
