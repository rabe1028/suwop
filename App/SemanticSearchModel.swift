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
            hits = []
        }
    }

    @Published var budgetMiB = 1536
    @Published var query = ""
    @Published private(set) var hits: [SimilarityHit] = []
    @Published private(set) var status: AnalysisStatus?
    @Published private(set) var inference: InferenceStatus?
    @Published private(set) var busy = false
    @Published private(set) var preparingSearch = false
    @Published private(set) var analyzing = false
    @Published private(set) var message = "写真の内容から検索できます。解析は端末内で行います。"
    /// Set when this device or build cannot run the bundled models; journals stay untouched.
    @Published private(set) var unavailable: String?
    private let store: LocalStore
    private lazy var runtime = EmbeddingRuntime { [weak self] in
        Task { @MainActor in self?.memoryPressure() }
    }

    private let image: @MainActor (EmbeddingJob) async throws -> EmbeddingPatches
    private let prepareModel: (@MainActor (ModelReadiness) async throws -> Void)?
    private let embedQuery: (@MainActor ([Int32]) async throws -> [Float])?
    private let embedImage: (@MainActor (EmbeddingPatches, [Int32]) async throws -> [Float])?
    private let measureMemory: (@MainActor () -> InferenceMemory)?
    private var memory: InferenceMemory {
        measureMemory?() ?? runtime.memory()
    }

    private var task: Task<Void, Never>?
    private var readiness: ModelReadiness = .unloaded
    private var closeTask: Task<Void, Never>?
    private var idleRelease: Task<Void, Never>?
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
        self.prepareModel = prepareModel
        self.embedQuery = embedQuery
        self.embedImage = embedImage
        self.measureMemory = measureMemory
        self.image = image
    }

    func restore() async {
        let spec = prepareModel == nil ? try? await store.inferenceSpec(dimensions: dimensions) : nil
        if let spec, !EmbeddingRuntime.hasNeuralEngine || EmbeddingRuntime.bundledModels(spec) == nil {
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
            } catch { persistenceError = error.localizedDescription }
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
        if activeScenes.isEmpty, inference?.state == "running" {
            requestBackgroundTime?()
        }
        suspended = activeScenes.isEmpty && !background
        if suspended {
            task?.cancel()
        } else {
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
            if suspended {
                task?.cancel()
            }
        }
        if inference == nil {
            await restore()
        }
        wake()
        await withTaskCancellationHandler {
            while let current = task, !Task.isCancelled {
                await current.value
            }
        } onCancel: {
            Task { @MainActor in self.task?.cancel() }
        }
        guard !Task.isCancelled else {
            if inference?.state == "running" {
                requestBackgroundTime?()
            }
            return false
        }
        return true
    }

    func search() {
        guard task == nil, selectionTask == nil, !pausing, !suspended, status?.model.dimensions == Int64(dimensions),
              let key = status?.modelKey else { return }
        hits = []
        let submittedQuery = query
        let submittedDimensions = dimensions
        startOperation(.query)
        task = Task { [weak self] in
            guard let self else { return }
            defer { finishOperation() }
            let tokens: [Int32]
            do { tokens = try await store.queryTokens(submittedQuery) } catch {
                if !Task.isCancelled {
                    message = error.localizedDescription
                }
                return
            }
            do {
                try await store.setInferenceBudget(key: key, budget: UInt64(budgetMiB) << 20)
                try await loadIfAdmitted(.text, key: key, query: true)
                let vector = if let embedQuery {
                    try await embedQuery(tokens)
                } else {
                    try await runtime.embedding(tokens: tokens)
                }
                try Task.checkCancellation()
                guard try await store.admitInference(key: key, memory: memory, loaded: true, query: true) else {
                    await unload()
                    throw SuwopError("メモリ予算に達しました。")
                }
                let projected = try await store.projectEmbedding(vector, dimensions: submittedDimensions)
                let results = try await store.search(modelKey: key, vector: projected)
                try Task.checkCancellation()
                hits = results
                message = hits.isEmpty ? "該当する写真がありません。索引の進捗を確認してください。" : "\(hits.count) 件の候補"
            } catch {
                // Query failures do not change the photo journal. Rust admission
                // already persists a pause if the shared memory budget is exceeded.
                if !Task.isCancelled, !(error is CancellationError) {
                    message = error.localizedDescription
                }
            }
            await releaseUnlessRetained()
            await refresh()
        }
    }

    func persistBudget() async {
        guard let key = inference?.modelKey else { return }
        do {
            try await store.setInferenceBudget(key: key, budget: UInt64(budgetMiB) << 20)
        } catch {
            message = error.localizedDescription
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
            hits = []
            status = selected.analysis
            inference = selected.inference
            if let inference {
                budgetMiB = Int(inference.budgetBytes >> 20)
            }
            prepareSearchIfNeeded()
        } catch {
            guard revision == selectionRevision, task == nil, !pausing else { return }
            selectionTask = nil
            if !(error is CancellationError) {
                message = error.localizedDescription
            }
        }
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
        if needsWork, !suspended {
            wake()
        }
        prepareSearchIfNeeded()
        if task == nil, readiness != .unloaded {
            if canRetainModels {
                scheduleIdleRelease()
            } else {
                closeModels()
            }
        }
    }

    private var canRetainModels: Bool {
        readiness != .unloaded && !searchScenes.isEmpty && !suspended && !pausing && !memory.pressure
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
        guard !readiness.satisfies(.text) else { return }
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
    static let unavailableMessage = "この端末またはビルドでは写真の内容検索を利用できません。Neural Engine と同梱モデルが必要です。"

    private func prepareRuntime(_ requirement: ModelReadiness) async throws {
        try Task.checkCancellation()
        if let prepareModel {
            try await prepareModel(requirement)
            return
        }
        guard try await Self.prepareBundledRuntime(
            runtime, store: store, dimensions: dimensions, requirement: requirement
        ) else {
            unavailable = Self.unavailableMessage
            throw SuwopError(Self.unavailableMessage)
        }
    }

    private func loadIfAdmitted(
        _ requirement: ModelReadiness, key: String, query: Bool = false, preview: Bool = false
    ) async throws {
        await closeTask?.value
        try Task.checkCancellation()
        if !readiness.satisfies(requirement) {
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
                memory: memory,
                loaded: false,
                query: query,
                preview: preview
            ) else {
                throw SuwopError("メモリ予算またはメモリ不足のため停止しました。")
            }
            try await prepareRuntime(requirement)
            readiness = requirement
            try Task.checkCancellation()
        }
        guard try await store.admitInference(key: key, memory: memory, loaded: true, query: query, preview: preview)
        else {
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
            guard let job = try await store.pending(modelKey: key, limit: 1).first else { break }
            try await loadIfAdmitted(.vision, key: key)
            message = "写真を1枚ずつ解析しています…"
            let proceed = try await perform(job: job) {
                let patches = try await self.image(job)
                try Task.checkCancellation()
                let tokens = try await self.store.imageTokens(softTokens: patches.softTokens)
                let vector = if let embedImage = self.embedImage {
                    try await embedImage(patches, tokens)
                } else {
                    try await self.runtime.embedding(patches: patches, tokens: tokens)
                }
                try Task.checkCancellation()
                guard try await self.store.admitInference(key: key, memory: self.memory, loaded: true) else {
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
            await self.refresh()
            return self.status
        }, suspended: { self.suspended })
        message = inference?.error ?? status?.error ?? (inference?.state == "paused"
            ? "停止中。未処理の写真から再開できます。" : "解析済みの写真から検索できます。")
    }

    /// Rust determines whether a failure still belongs to a current job.
    /// The operation is injected so native I/O failure handling can be tested without model weights.
    func perform(job: EmbeddingJob, operation: @MainActor () async throws -> Void) async throws -> Bool {
        do {
            try await operation()
            return true
        } catch {
            try Task.checkCancellation()
            if error is CancellationError {
                throw error
            }
            let reason = String(bytes: error.localizedDescription.utf8.prefix(480), encoding: .utf8)
                ?? "写真を解析できません。"
            let paused = try await store.failInferenceJob(key: job.modelKey, jobID: job.id, reason: reason)
            await refresh()
            return !paused
        }
    }

    private func refresh() async {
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
        guard readiness != .unloaded else { return }
        readiness = .unloaded
        let runtime = runtime
        closeTask = Task { await runtime.close() }
    }

    private func unload() async {
        closeModels()
        await closeTask?.value
    }

    private func failed(_ error: Error) async {
        if Task.isCancelled || error is CancellationError {
            return
        }
        // The Neural Engine may be unavailable only in the background; stop without pausing.
        if background, error is EmbeddingRuntime.CanaryMismatch {
            message = error.localizedDescription
            suspended = true
            return
        }
        message = error.localizedDescription
        if let key = inference?.modelKey {
            try? await store.pauseInference(
                key: key,
                reason: String(bytes: message.utf8.prefix(480), encoding: .utf8) ?? "推論エラーのため停止しました。"
            )
        }
        await refresh()
    }
}
