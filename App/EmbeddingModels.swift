import Foundation
import SuwopShell

@MainActor final class EmbeddingModels {
    struct Substitutes {
        var prepare: (@MainActor (SemanticSearchModel.ModelReadiness) async throws -> Void)?
        var embedText: (@MainActor ([Int32]) async throws -> [Float])?
        var embedPhoto: (@MainActor (EmbeddingPatches, [Int32]) async throws -> [Float])?
        var measureMemory: (@MainActor () -> InferenceMemory)?
    }

    private struct EmbeddedText {
        let tokens: [Int32]
        let vector: [Float]
    }

    private let store: LocalStore
    private let substitutes: Substitutes
    private var closing: Task<Void, Never>?
    private var lastText: EmbeddedText?
    private(set) var readiness = SemanticSearchModel.ModelReadiness.unloaded
    var onMemoryPressure: (@MainActor () -> Void)?
    private lazy var runtime = EmbeddingRuntime { [weak self] in
        Task { @MainActor in self?.onMemoryPressure?() }
    }

    init(store: LocalStore, substitutes: Substitutes) {
        self.store = store
        self.substitutes = substitutes
    }

    var memory: InferenceMemory {
        substitutes.measureMemory?() ?? runtime.memory()
    }

    func isAvailable(dimensions: UInt32) async -> Bool {
        guard substitutes.prepare == nil, let spec = try? await store.inferenceSpec(dimensions: dimensions) else {
            return true
        }
        return EmbeddingRuntime.hasNeuralEngine && EmbeddingRuntime.bundledModels(spec) != nil
    }

    func prepare(_ requirement: SemanticSearchModel.ModelReadiness, dimensions: UInt32) async throws -> Bool {
        try Task.checkCancellation()
        if let prepare = substitutes.prepare {
            try await prepare(requirement)
        } else {
            guard try await prepareBundled(requirement, dimensions: dimensions) else { return false }
        }
        readiness = requirement
        try Task.checkCancellation()
        return true
    }

    private func prepareBundled(
        _ requirement: SemanticSearchModel.ModelReadiness, dimensions: UInt32
    ) async throws -> Bool {
        let spec = try await store.inferenceSpec(dimensions: dimensions)
        guard EmbeddingRuntime.hasNeuralEngine,
              let directory = EmbeddingRuntime.bundledModels(spec) else { return false }
        let textCanaries = try await store.textEmbeddingCanaries(spec)
        let imageCanary: EmbeddingCanary? = if requirement == .vision {
            try await store.embeddingCanary(spec)
        } else {
            nil
        }
        try await runtime.load(
            models: directory,
            lockDirectory: store.inferenceLockDirectory,
            textCanaries: textCanaries,
            imageCanary: imageCanary
        )
        return true
    }

    /// Narrowing a search by date keeps its words, so the last vector often answers without the models.
    func rememberedVector(tokens: [Int32]) -> [Float]? {
        lastText?.tokens == tokens ? lastText?.vector : nil
    }

    func embed(tokens: [Int32]) async throws -> [Float] {
        let vector = if let embedText = substitutes.embedText {
            try await embedText(tokens)
        } else {
            try await runtime.embedding(tokens: tokens)
        }
        lastText = EmbeddedText(tokens: tokens, vector: vector)
        return vector
    }

    func embed(patches: EmbeddingPatches, tokens: [Int32]) async throws -> [Float] {
        if let embedPhoto = substitutes.embedPhoto {
            return try await embedPhoto(patches, tokens)
        }
        return try await runtime.embedding(patches: patches, tokens: tokens)
    }

    func close() {
        guard readiness != .unloaded else { return }
        readiness = .unloaded
        let runtime = runtime
        closing = Task { await runtime.close() }
    }

    func finishClosing() async {
        await closing?.value
    }
}
