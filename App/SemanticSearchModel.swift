import Foundation
import SuwopShell
import SwiftUI

/// Presents the Rust job journal and executes one native inference effect at a time.
@MainActor final class SemanticSearchModel: ObservableObject {
    @Published var dimensions: UInt32 = 256 {
        didSet {
            guard dimensions != oldValue else { return }
            selectionRevision += 1
            status = nil
            inference = nil
        }
    }

    @Published var budgetMiB = 1536
    weak var library: LibraryModel?
    var findings: PhotoFindings?
    @Published private(set) var status: AnalysisStatus?
    @Published private(set) var inference: InferenceStatus?
    @Published private(set) var busy = false
    @Published private(set) var preparingSearch = false
    @Published private(set) var analyzing = false
    @Published private(set) var message = "写真の内容から検索できます。解析は端末内で行います。"
    /// Set when this device or build cannot run the bundled models; journals stay untouched.
    @Published private(set) var unavailable: String?
    let store: LocalStore
    private let models: EmbeddingModels
    private let image: @MainActor (EmbeddingJob) async throws -> EmbeddingPatches
    private var task: Task<Void, Never>?
    private var idleRelease: Task<Void, Never>?
    private var waitingSearch: ContentSearch?
    private var searchScenes: Set<String> = []
    private var warmupRequested = false
    private enum Operation { case analysis, query, warmup }
    private var operation: Operation?
    private var suspended = false
    private var activeScenes: Set<String> = []
    private var needsWork = false
    private var selectionTask: Task<InferenceSelection, Error>?
    private var selectionRevision = 0
    private var pausing = false
    private var background = false
    /// Asks the system for background time when the last scene leaves with analysis running.
    var requestBackgroundTime: (@MainActor () -> Void)?

    init(
        store: LocalStore,
        prepareModel: (@MainActor (ModelReadiness) async throws -> Void)? = nil,
        embedQuery: (@MainActor ([Int32]) async throws -> [Float])? = nil,
        embedImage: (@MainActor (EmbeddingPatches, [Int32]) async throws -> [Float])? = nil,
        measureMemory: (@MainActor () -> InferenceMemory)? = nil,
        image: @escaping @MainActor (EmbeddingJob) async throws -> EmbeddingPatches
    ) {
        self.store = store
        self.image = image
        models = EmbeddingModels(store: store, substitutes: .init(
            prepare: prepareModel, embedText: embedQuery, embedPhoto: embedImage, measureMemory: measureMemory
        ))
        models.onMemoryPressure = { [weak self] in self?.memoryPressure() }
    }

    func restore() async {
        if await !models.isAvailable(dimensions: dimensions) {
            unavailable = Self.unavailableMessage
            message = Self.unavailableMessage
        }
        guard task == nil, selectionTask == nil, !pausing else { return }
        let revision = selectionRevision
        guard let selection = try? await store.selectedInference(),
              let value = UInt32(exactly: selection.model.dimensions) else { return }
        guard revision == selectionRevision, task == nil, !pausing else { return }
        dimensions = value
        status = selection.analysis
        inference = selection.inference
        if let inference {
            budgetMiB = Int(inference.budgetBytes >> 20)
            message = inference.error ?? status?.error ?? (inference.state == "paused"
                ? "停止中。未処理の写真から再開できます。" : "未処理の写真を確認しています。")
        }
        wake()
        prepareSearchIfNeeded()
    }

    private enum StartIntent {
        case resume, rebuild, exclude(String)
    }

    func start(rebuild: Bool = false) {
        begin(rebuild ? .rebuild : .resume)
    }

    func excludeFailed() {
        guard let job = inference?.failedJob else { return }
        begin(.exclude(job))
    }

    private func begin(_ intent: StartIntent) {
        guard task == nil, !pausing else { return }
        selectionRevision += 1
        startOperation(.analysis)
        task = Task { [weak self] in
            guard let self else { return }
            defer { finishOperation() }
            do {
                selectionTask?.cancel()
                _ = try? await selectionTask?.value
                selectionTask = nil
                let configured: InferenceStatus
                if case let .exclude(job) = intent {
                    guard let key = inference?.modelKey else { throw SuwopError("解析状態を確認してください。") }
                    configured = try await store.skipFailedInference(
                        key: key,
                        jobID: job,
                        budget: UInt64(budgetMiB) << 20
                    )
                } else {
                    configured = try await store.configureInference(
                        dimensions: dimensions,
                        budget: UInt64(budgetMiB) << 20
                    )
                }
                inference = configured
                if case .rebuild = intent {
                    guard let selected = try await store.status().first(where: { $0.modelKey == configured.modelKey })
                    else {
                        throw SuwopError("再作成する検索データを取得できません。")
                    }
                    try await store.rebuild(modelKey: configured.modelKey, budget: selected.budget)
                }
                await refresh()
                try await runPending()
            } catch { await failed(error) }
            await releaseUnlessRetained()
        }
    }

    func wake() {
        needsWork = true
        guard !suspended, !pausing, task == nil, inference?.state == "running" else { return }
        needsWork = false
        startOperation(.analysis)
        task = Task { [weak self] in
            guard let self else { return }
            defer { finishOperation() }
            do {
                try await runPending()
            } catch { await failed(error) }
            await releaseUnlessRetained()
        }
    }

    func pause() async {
        guard !pausing else { return }
        pausing = true
        warmupRequested = false
        busy = true
        selectionRevision += 1
        defer {
            pausing = false
            busy = false
            answerWaitingSearch()
        }
        needsWork = false
        task?.cancel()
        await task?.value
        // Configuration may have been awaiting SQLite when Pause was pressed.
        // Persist the pause after that operation drains so it cannot resume us later.
        needsWork = false
        var persistenceError: String?
        if let key = inference?.modelKey {
            do {
                try await store.pauseInference(key: key)
                try await store.setPaused(true, modelKey: key)
            } catch { persistenceError = error.userFacingMessage }
        }
        await unload()
        await refresh()
        message = persistenceError.map { "処理は停止しましたが、停止状態を保存できません：\($0)" }
            ?? "停止しました。完了した写真は保持しています。"
    }

    func scene(id: String, active: Bool) {
        if active {
            activeScenes.insert(id)
        } else {
            activeScenes.remove(id)
            presentContentSearch(sceneID: id, presented: false)
        }
        if activeScenes.isEmpty, inference?.state == "running" || findings?.wantsBackgroundTime == true {
            requestBackgroundTime?()
        }
        suspended = activeScenes.isEmpty && !background
        findings?.follow(foreground: !activeScenes.isEmpty, background: background)
        if suspended {
            task?.cancel()
        } else {
            answerWaitingSearch()
            wake()
            prepareSearchIfNeeded()
        }
    }

    /// Runs pending analysis until none is left or the background task is cancelled.
    /// Returns false when the system interrupted it; the remaining photos are requested again.
    func analyzeInBackground() async -> Bool {
        background = true
        suspended = false
        defer {
            background = false
            suspended = activeScenes.isEmpty
            findings?.follow(foreground: !activeScenes.isEmpty, background: false)
            if suspended {
                task?.cancel()
            }
        }
        if inference == nil {
            await restore()
        }
        wake()
        findings?.follow(foreground: !activeScenes.isEmpty, background: true)
        await withTaskCancellationHandler {
            while let current = task, !Task.isCancelled {
                await current.value
            }
            await findings?.reading.untilIdle()
        } onCancel: {
            Task { @MainActor in
                self.task?.cancel()
                self.findings?.reading.interrupt()
            }
        }
        guard !Task.isCancelled else {
            if inference?.state == "running" || findings?.wantsBackgroundTime == true {
                requestBackgroundTime?()
            }
            return false
        }
        return true
    }

    func persistBudget() async {
        guard let key = inference?.modelKey else { return }
        do {
            try await store.setInferenceBudget(key: key, budget: UInt64(budgetMiB) << 20)
        } catch {
            message = error.userFacingMessage
        }
    }

    func selectDimensions() async {
        guard task == nil, !pausing else { return }
        selectionRevision += 1
        let revision = selectionRevision
        let selectedDimensions = dimensions
        let previous = selectionTask
        previous?.cancel()
        // Drain an already-issued write before persisting a newer picker choice.
        // Cancelled selections that have not reached SQLite never write at all.
        let pending = Task {
            _ = try? await previous?.value
            try Task.checkCancellation()
            return try await store.selectInference(dimensions: selectedDimensions)
        }
        selectionTask = pending
        do {
            let selected = try await pending.value
            guard revision == selectionRevision, task == nil, !pausing else { return }
            selectionTask = nil
            status = selected.analysis
            inference = selected.inference
            if let inference {
                budgetMiB = Int(inference.budgetBytes >> 20)
            }
            answerWaitingSearch()
            prepareSearchIfNeeded()
        } catch {
            guard revision == selectionRevision, task == nil, !pausing else { return }
            selectionTask = nil
            if !(error is CancellationError) {
                message = error.userFacingMessage
            }
            answerWaitingSearch()
        }
    }
}

/// Only the latest search is answered. Analysis yields to it between photos.
extension SemanticSearchModel {
    var canSearch: Bool {
        unavailable == nil && searchableKey != nil && status?.activeGeneration != nil
    }

    private var searchableKey: String? {
        status?.model.dimensions == Int64(dimensions) ? status?.modelKey : nil
    }

    func similar(to text: String, within spec: BrowserOptions? = nil) async throws -> [SemanticHit] {
        let id = UUID()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { reply in
                dropWaitingSearch()
                waitingSearch = ContentSearch(id: id, text: text, spec: spec, reply: reply)
                answerWaitingSearch()
            }
        } onCancel: {
            Task { @MainActor [weak self] in
                if self?.waitingSearch?.id == id {
                    self?.dropWaitingSearch()
                }
            }
        }
    }

    private func dropWaitingSearch() {
        waitingSearch?.reply.resume(throwing: CancellationError())
        waitingSearch = nil
    }

    private func answerWaitingSearch() {
        guard waitingSearch != nil, task == nil, selectionTask == nil, !pausing, !suspended else { return }
        guard let key = searchableKey else {
            dropWaitingSearch()
            return
        }
        startOperation(.query)
        task = Task { [weak self] in
            guard let self else { return }
            defer { finishOperation() }
            await answerSearch(key: key)
            await releaseUnlessRetained()
            await refresh()
        }
    }

    /// Query failures do not change the photo journal. Rust admission already
    /// persists a pause if the shared memory budget is exceeded.
    private func answerSearch(key: String) async {
        guard let search = waitingSearch else { return }
        waitingSearch = nil
        do {
            try await search.reply.resume(returning: compare(search, key: key))
        } catch {
            search.reply.resume(throwing: error)
        }
    }

    private func compare(_ search: ContentSearch, key: String) async throws -> [SemanticHit] {
        let tokens = try await store.queryTokens(search.text)
        let selectedDimensions = dimensions
        let vector: [Float]
        if let remembered = models.rememberedVector(tokens: tokens) {
            vector = remembered
        } else {
            try await store.setInferenceBudget(key: key, budget: UInt64(budgetMiB) << 20)
            try await loadIfAdmitted(.text, key: key, query: true)
            vector = try await models.embed(tokens: tokens)
            try Task.checkCancellation()
            guard try await store.admitInference(key: key, memory: models.memory, loaded: true, query: true) else {
                await unload()
                throw SuwopError("メモリ予算に達しました。")
            }
        }
        let projected = try await store.projectEmbedding(vector, dimensions: selectedDimensions)
        let found = try await semanticHits(key, vector: projected, within: search.spec)
        try Task.checkCancellation()
        return found
    }
}

/// The foreground search panel owns a bounded native model lease.
extension SemanticSearchModel {
    private func startOperation(_ kind: Operation) {
        idleRelease?.cancel()
        idleRelease = nil
        operation = kind
        busy = true
        analyzing = kind == .analysis
    }

    private func finishOperation() {
        busy = pausing
        analyzing = false
        preparingSearch = false
        task = nil
        operation = nil
        answerWaitingSearch()
        if needsWork, !suspended {
            wake()
        }
        prepareSearchIfNeeded()
        if task == nil, models.readiness != .unloaded {
            if canRetainModels {
                scheduleIdleRelease()
            } else {
                closeModels()
            }
        }
    }

    private var canRetainModels: Bool {
        models.readiness != .unloaded && !searchScenes.isEmpty && !suspended && !pausing && !models.memory.pressure
    }

    /// Tabs can stay mounted when not selected. Only explicitly visible content-search panels own a lease.
    func presentContentSearch(sceneID: String, presented: Bool) {
        let wasEmpty = searchScenes.isEmpty
        if presented {
            searchScenes.insert(sceneID)
        } else {
            searchScenes.remove(sceneID)
        }
        guard wasEmpty != searchScenes.isEmpty else { return }
        if presented {
            warmupRequested = true
            prepareSearchIfNeeded()
        } else {
            warmupRequested = false
            dropWaitingSearch()
            if operation == .query || operation == .warmup {
                task?.cancel()
            }
            if task == nil {
                closeModels()
            }
        }
    }

    private func prepareSearchIfNeeded() {
        guard warmupRequested, task == nil, selectionTask == nil, !pausing, !suspended, unavailable == nil,
              let status, status.activeGeneration != nil, status.model.dimensions == Int64(dimensions) else { return }
        warmupRequested = false
        guard !models.readiness.satisfies(.text) else { return }
        startOperation(.warmup)
        preparingSearch = true
        task = Task { [weak self] in
            guard let self else { return }
            defer { finishOperation() }
            do {
                try await loadIfAdmitted(.text, key: status.modelKey, query: true, preview: true)
            } catch {
                // An opportunistic warm-up must neither pause the photo journal nor hide a usable index.
                await unload()
            }
            await releaseUnlessRetained()
        }
    }

    private func scheduleIdleRelease() {
        // Bound the retained buffers and the native inference lock even if the tab is left open.
        idleRelease = Task { [weak self] in
            do { try await Task.sleep(for: .seconds(30)) } catch { return }
            guard let self, task == nil else { return }
            closeModels()
        }
    }

    private func memoryPressure() {
        warmupRequested = false
        if operation == .warmup {
            task?.cancel()
        }
        if task == nil {
            closeModels()
        }
    }
}

/// Native execution and checkpoint scheduling; all job decisions are persisted by Rust.
extension SemanticSearchModel {
    private func loadIfAdmitted(
        _ requirement: ModelReadiness, key: String, query: Bool = false, preview: Bool = false
    ) async throws {
        await models.finishClosing()
        try Task.checkCancellation()
        if !models.readiness.satisfies(requirement) {
            if query {
                preparingSearch = true
            }
            defer {
                if query {
                    preparingSearch = false
                }
            }
            // Text-ready is not vision-ready: the first image load still needs the cold reserve.
            guard try await store.admitInference(
                key: key,
                memory: models.memory,
                loaded: false,
                query: query,
                preview: preview
            ) else {
                throw SuwopError("メモリ予算またはメモリ不足のため停止しました。")
            }
            guard try await models.prepare(requirement, dimensions: dimensions) else {
                unavailable = Self.unavailableMessage
                throw SuwopError(Self.unavailableMessage)
            }
        }
        guard try await store.admitInference(
            key: key, memory: models.memory, loaded: true, query: query, preview: preview
        ) else {
            await unload()
            throw SuwopError("メモリ予算またはメモリ不足のため停止しました。")
        }
        try Task.checkCancellation()
    }

    private func runPending() async throws {
        guard let key = inference?.modelKey else { return }
        // A catalog wake can race the picker's asynchronous persistence task.
        // Apply the displayed budget before any automatic model work or admission.
        try await store.setInferenceBudget(key: key, budget: UInt64(budgetMiB) << 20)
        while !suspended {
            try Task.checkCancellation()
            await answerSearch(key: key)
            guard let job = try await store.pending(modelKey: key, limit: 1).first else { break }
            try await loadIfAdmitted(.vision, key: key)
            message = "写真を1枚ずつ解析しています…"
            let proceed = try await perform(job: job) {
                let patches = try await self.image(job)
                try Task.checkCancellation()
                let tokens = try await self.store.imageTokens(softTokens: patches.softTokens)
                let vector = try await self.models.embed(patches: patches, tokens: tokens)
                try Task.checkCancellation()
                guard try await self.store.admitInference(key: key, memory: self.models.memory, loaded: true) else {
                    await self.unload()
                    return
                }
                let projected = try await self.store.projectEmbedding(vector, dimensions: self.dimensions)
                try await self.store.submit(
                    modelKey: key,
                    embeddings: [EmbeddingInput(jobId: job.id, vector: projected.map(Double.init))]
                )
            }
            await refresh()
            if !proceed || inference?.state != "running" {
                break
            }
        }
        await releaseUnlessRetained()
        await refresh()
        // Wait for durable vector publication without keeping buffers solely for indexing.
        try await Self.waitForPublication(snapshot: {
            await self.answerSearch(key: key)
            await self.refresh()
            return self.status
        }, suspended: { self.suspended })
        message = inference?.error ?? status?.error ?? (inference?.state == "paused"
            ? "停止中。未処理の写真から再開できます。" : "解析済みの写真から検索できます。")
    }

    func refresh() async {
        guard let key = inference?.modelKey else { return }
        status = try? await store.status().first { $0.modelKey == key }
        inference = try? await store.inferenceStatus(key: key)
    }

    private func releaseUnlessRetained() async {
        if Task.isCancelled || !canRetainModels {
            await unload()
        }
    }

    private func closeModels() {
        idleRelease?.cancel()
        idleRelease = nil
        models.close()
    }

    private func unload() async {
        closeModels()
        await models.finishClosing()
    }

    private func failed(_ error: Error) async {
        if Task.isCancelled || error is CancellationError {
            return
        }
        // The Neural Engine may be unavailable only in the background; stop without pausing.
        if background, error is EmbeddingRuntime.CanaryMismatch {
            message = error.userFacingMessage
            suspended = true
            return
        }
        message = error.userFacingMessage
        if let key = inference?.modelKey {
            try? await store.pauseInference(
                key: key,
                reason: String(bytes: message.utf8.prefix(480), encoding: .utf8) ?? "推論エラーのため停止しました。"
            )
        }
        await refresh()
    }
}
