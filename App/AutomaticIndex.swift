import Foundation
import SuwopShell
import SwiftUI

/// One worker per library, regardless of window count. The foreground lanes
/// always preempt PhotoKit reads and never wait for the next scheduling tick.
@MainActor final class AutomaticIndex {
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
        guard !scenes.isEmpty, !library.hasLaneWork else { return }
        worker = Task(priority: .background) { [weak library, network] in
            // Download notifications can interrupt the same page. Yield to
            // history, then re-read through the normal revision and grant checks.
            var delay = Duration.seconds(network && afterObservation ? 1 : 5)
            while !Task.isCancelled {
                do {
                    try await Task.sleep(for: delay)
                    guard let library else { return }
                    let info = ProcessInfo.processInfo
                    guard !info.isLowPowerModeEnabled,
                          info.thermalState == .nominal || info.thermalState == .fair
                    else {
                        delay = .seconds(60)
                        continue
                    }
                    let started = ContinuousClock.now
                    if network {
                        let more = try await CloudIndexBudget.run {
                            try await library.indexNextPage(network: true)
                        }
                        // A download can take minutes. Never sleep for its full duration again.
                        delay = more ? .seconds(2) : .seconds(300)
                    } else {
                        let more = try await library.indexNextPage(network: false)
                        delay = more ? max(.seconds(2), started.duration(to: .now)) : .seconds(300)
                    }
                } catch {
                    delay = .seconds(60)
                }
            }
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
    @AppStorage("autoIndexApple") private var enabled = true
    @AppStorage("autoIndexCloud") private var network = false

    var body: some View {
        Toggle("Appleの原本を自動照合", isOn: $enabled)
        Toggle("自動照合でiCloudからの取得を許可", isOn: $network)
            .disabled(!enabled)
    }
}
