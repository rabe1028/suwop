import SuwopShell
import SwiftUI

enum InsightAnswer {
    case found([InsightOutcome])
    /// Kept as failures, so that the photo is offered again only when the user asks for it.
    case failed([InsightOutcome])
    /// This photo alone has no usable picture, which says nothing about the next one.
    case unreadable([InsightOutcome])
    /// The photo changed or may no longer be shown. A later pass decides again.
    case skipped
    /// The source did not answer. Nothing is kept, because nothing is known about the photo.
    case unreachable
}

/// Hands pending photos to one kind of analysis and stores the findings in groups.
/// Rust decides which photos are offered and which findings are still wanted.
@MainActor final class InsightWorker: ObservableObject {
    struct Job {
        let kinds: [InsightKind]
        let version: Int
        let texts: Texts
        /// Where the choice of the user outlives the app. Nil asks for it again after every pass.
        let setting: String?
        let source: (StoredAsset) -> String
        var begin: @MainActor () async -> Void = {}
        var end: @MainActor () async -> Void = {}
        let find: @MainActor (InsightKind, StoredAsset) async throws -> InsightAnswer
    }

    struct Texts {
        let working: String
        let finished: String
        let stopped: String
        let unreachable: String
    }

    struct Surroundings {
        var waitsForOthers: @MainActor () -> Bool = { false }
        var needsRest: @MainActor () -> Bool = DeviceRest.isNeeded
        var show: @MainActor () async -> Void = {}
    }

    struct Pace {
        var save = Duration.seconds(15)
        var show = Duration.seconds(30)
        var wait = Duration.seconds(1)
        var rest = Duration.seconds(60)
    }

    static let missesBeforeSkipping = 3
    @Published private(set) var progress: InsightProgress?
    @Published private(set) var isOn: Bool
    @Published private(set) var isRunning = false
    @Published private(set) var message: String?
    private let store: LocalStore
    private let job: Job
    private let surroundings: Surroundings
    private let pace: Pace
    private var task: Task<Void, Never>?
    private var isAllowed = false
    private var needsWork = false
    private var isInterrupted = false
    private var misses: [String: Int] = [:]
    private var results: [InsightResult] = []
    private var savedAt = ContinuousClock.now
    private var shownAt = ContinuousClock.now
    private var hasUnseenFindings = false

    init(store: LocalStore, job: Job, surroundings: Surroundings = Surroundings(), pace: Pace = Pace()) {
        self.store = store
        self.job = job
        self.surroundings = surroundings
        self.pace = pace
        isOn = job.setting.map(UserDefaults.standard.bool(forKey:)) ?? false
    }

    func start() {
        turn(on: true)
        wake()
    }

    func stop() async {
        turn(on: false)
        needsWork = false
        task?.cancel()
        await task?.value
        if !isOn {
            tell(job.texts.stopped)
        }
    }

    func retryFailed() async {
        do {
            for kind in job.kinds {
                try await store.retryFailedInsights(kind)
            }
            start()
        } catch {
            tell(error.userFacingMessage)
        }
    }

    func allow(_ allowed: Bool) {
        isAllowed = allowed
        if allowed {
            wake()
        } else {
            task?.cancel()
        }
    }

    func wake() {
        guard isOn, isAllowed else { return }
        guard task == nil else {
            needsWork = true
            return
        }
        needsWork = false
        isInterrupted = false
        isRunning = true
        task = Task {
            await run()
            task = nil
            isRunning = false
            if needsWork, !isInterrupted {
                wake()
            }
        }
    }

    func untilIdle() async {
        while let task {
            await task.value
        }
    }

    /// Ends the work at hand without starting over, until the next wake.
    func interrupt() {
        isInterrupted = task != nil
        task?.cancel()
    }

    func refresh() async {
        var kinds: [InsightProgress] = []
        for kind in job.kinds {
            guard let found = try? await store.insightProgress(kind, version: job.version) else { return }
            kinds.append(found)
        }
        progress = .leastAdvanced(of: kinds)
    }

    private func turn(on: Bool) {
        isOn = on
        if let setting = job.setting {
            UserDefaults.standard.set(on, forKey: setting)
        }
    }

    private func tell(_ text: String?) {
        if message != text {
            message = text
        }
    }
}

private extension InsightWorker {
    var reachesEverything: Bool {
        misses.values.allSatisfy { $0 < Self.missesBeforeSkipping }
    }

    func run() async {
        misses = [:]
        await job.begin()
        do {
            for kind in job.kinds {
                try await drain(kind)
            }
            tell(reachesEverything ? job.texts.finished : job.texts.unreachable)
        } catch {
            if !Task.isCancelled {
                tell(error.userFacingMessage)
            }
        }
        if job.setting == nil, !Task.isCancelled {
            turn(on: false)
        }
        await job.end()
        await showFindings()
        await refresh()
    }

    func drain(_ kind: InsightKind) async throws {
        var after: Int64?
        repeat {
            let page = try await store.pendingInsights(kind, version: job.version, after: after)
            do {
                for asset in page.assets where misses[job.source(asset), default: 0] < Self.missesBeforeSkipping {
                    try await untilUndisturbed()
                    try await analyze(asset, for: kind)
                    if savedAt.duration(to: .now) >= pace.save {
                        try await save()
                    }
                }
            } catch {
                try? await save()
                throw error
            }
            try await save()
            after = page.next
        } while after != nil
    }

    func untilUndisturbed() async throws {
        try Task.checkCancellation()
        while true {
            if surroundings.needsRest() {
                tell("端末の温度が高いか、低電力モードのため休止しています。")
                try await Task.sleep(for: pace.rest)
            } else if surroundings.waitsForOthers() {
                tell("ほかの解析が終わるのを待っています。")
                try await Task.sleep(for: pace.wait)
            } else {
                tell(job.texts.working)
                return
            }
        }
    }

    func analyze(_ asset: StoredAsset, for kind: InsightKind) async throws {
        let source = job.source(asset)
        switch try await answer(asset, for: kind) {
        case let .found(outcomes):
            misses[source] = 0
            keep(outcomes, for: asset)
        case let .failed(outcomes):
            misses[source, default: 0] += 1
            keep(outcomes, for: asset)
        case let .unreadable(outcomes):
            keep(outcomes, for: asset)
        case .unreachable:
            misses[source, default: 0] += 1
        case .skipped:
            break
        }
    }

    func answer(_ asset: StoredAsset, for kind: InsightKind) async throws -> InsightAnswer {
        do {
            let answer = try await job.find(kind, asset)
            try Task.checkCancellation()
            return answer
        } catch {
            try Task.checkCancellation()
            return .skipped
        }
    }

    func keep(_ outcomes: [InsightOutcome], for asset: StoredAsset) {
        results += outcomes.map { InsightResult(key: asset.key, outcome: $0, revision: asset.revision) }
    }

    func save() async throws {
        savedAt = .now
        guard !results.isEmpty else { return }
        let batch = results
        results = []
        let receipt = try await store.submitInsights(batch, version: job.version)
        hasUnseenFindings = hasUnseenFindings || receipt.saved > 0
        await refresh()
        if shownAt.duration(to: .now) >= pace.show {
            await showFindings()
        }
    }

    func showFindings() async {
        guard hasUnseenFindings else { return }
        hasUnseenFindings = false
        shownAt = .now
        await surroundings.show()
    }
}

extension InsightProgress {
    /// A photo counts as done once every kind has answered, so the slowest kind speaks for all.
    static func leastAdvanced(of kinds: [InsightProgress]) -> InsightProgress? {
        guard let done = kinds.map(\.done).min(), let failed = kinds.map(\.failed).max(),
              let pending = kinds.map(\.pending).max() else { return nil }
        return InsightProgress(done: done, failed: failed, pending: pending)
    }
}

@MainActor enum DeviceRest {
    static func isNeeded() -> Bool {
        let info = ProcessInfo.processInfo
        return info.isLowPowerModeEnabled || ![.nominal, .fair].contains(info.thermalState)
    }
}
