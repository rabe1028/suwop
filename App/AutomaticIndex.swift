import Foundation
import SuwopShell
import SwiftUI

/// One worker per library, regardless of window count. The foreground lanes
/// always preempt PhotoKit reads and never wait for the next scheduling tick.
@Observable @MainActor final class AutomaticIndex {
    private let window = CloudIndexWindow()
    private var localPages = 0
    private(set) var status: String?

    private var scenes = Set<String>()
    private var worker: Task<Void, Never>?
    private var network = false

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
        guard !scenes.isEmpty, !library.hasLaneWork else { return }
        worker = Task(priority: .background) { [weak self, weak library, network] in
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
                    let pending = library.pendingAppleCount
                    delay = try await step(network: network) { cloud in
                        try await library.indexNextPage(network: cloud)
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
        let requests = try await runtime.update(.object([
            "type": .string("autoIndex"),
            "network": .bool(network),
            "now": .number(Date().timeIntervalSince1970),
        ]))
        guard !requests.isEmpty else { return false }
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
        Toggle("自動照合でiCloudからの取得を許可", isOn: $network)
            .disabled(!enabled)
        if enabled, pending > 0, let status = index.status {
            Text("\(status)・未照合 \(pending) 件")
        }
    }
}
