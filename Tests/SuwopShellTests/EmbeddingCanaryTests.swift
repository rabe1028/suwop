import Foundation
@testable import SuwopShell
import Testing

/// Compiled models from `make coreml-models`; absent in CI, where only the pure checks run.
private let models = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    .appendingPathComponent("Generated/CoreMLModels/EmbeddingGemma2")
private let modelsRunnable = EmbeddingRuntime.hasNeuralEngine
    && FileManager.default.fileExists(atPath: models.appendingPathComponent("Encoder.mlmodelc").path)

private func withStore<T>(_ body: (LocalStore, URL) async throws -> T) async throws -> T {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    return try await body(LocalStore(root: root), root)
}

@Test func canaryRejectsVectorsAwayFromTheRecordedEmbedding() async throws {
    try await withStore { store, _ in
        let spec = try await store.inferenceSpec(dimensions: 256)
        let canary = try await store.embeddingCanary(spec)
        // 448×336 resizes to 432×336: 27×21 patches pooled 3×3.
        #expect(canary.patches.softTokens == 63)
        #expect(canary.accepts(canary.expected))
        #expect(!canary.accepts(canary.expected.map { -$0 }))
        #expect(!canary.accepts([]))
        // A CPU fallback measured cosine 0.60 against the Neural Engine output.
        let drifted = zip(canary.expected, canary.expected.reversed()).map { $0 * 0.6 + $1 * 0.8 }
        #expect(canary.cosine(drifted) < canary.minimumCosine)
        #expect(!canary.accepts(drifted))
    }
}

@Test func textCanaryPinsKnownQueryAndRejectsInvalidVectors() async throws {
    try await withStore { store, _ in
        let spec = try await store.inferenceSpec(dimensions: 256)
        let canaries = try await store.textEmbeddingCanaries(spec)
        #expect(canaries.count == 3)
        let canary = try #require(canaries.first)
        #expect(try await canary.tokens == (store.queryTokens("青い空と雲")))
        for sample in canaries {
            #expect(sample.expected.count == 768)
            let finite = sample.expected.allSatisfy(\.isFinite)
            #expect(finite)
            #expect(sample.accepts(sample.expected))
            #expect(!sample.accepts(sample.expected.map { -$0 }))
            #expect(!sample.accepts([]))
            #expect(!sample.accepts(Array(repeating: 0, count: 768)))
        }
    }
}

/// `SUWOP_RECORD_CANARY=<path>` writes the canary embedding instead of checking it.
@Test(.enabled(if: modelsRunnable)) func bundledModelsReproduceTheCanaryOnTheNeuralEngine() async throws {
    try await withStore { store, root in
        let spec = try await store.inferenceSpec(dimensions: 256)
        let canary = try await store.embeddingCanary(spec)
        let textCanaries = try await store.textEmbeddingCanaries(spec)
        let lock = root.appendingPathComponent("lock")
        if let path = ProcessInfo.processInfo.environment["SUWOP_RECORD_CANARY"] {
            let runtime = EmbeddingRuntime()
            let unchecked = EmbeddingCanary(
                patches: canary.patches, tokens: canary.tokens, expected: [], minimumCosine: -2
            )
            try await runtime.load(
                models: models,
                lockDirectory: lock,
                textCanaries: textCanaries,
                imageCanary: unchecked
            )
            let vector = try await runtime.embedding(patches: canary.patches, tokens: canary.tokens)
            await runtime.close()
            let bytes = vector.flatMap { withUnsafeBytes(of: $0.bitPattern.littleEndian, Array.init) }
            try Data(bytes).write(to: URL(fileURLWithPath: path))
            return
        }
        let runtime = EmbeddingRuntime()
        try await runtime.load(models: models, lockDirectory: lock, textCanaries: textCanaries, imageCanary: canary)
        let vector = try await runtime.embedding(patches: canary.patches, tokens: canary.tokens)
        await runtime.close()
        #expect(canary.cosine(vector) > 0.9999)

        let wrong = EmbeddingCanary(
            patches: canary.patches,
            tokens: canary.tokens,
            expected: canary.expected.map { -$0 },
            minimumCosine: canary.minimumCosine
        )
        let rejecting = EmbeddingRuntime()
        await #expect(throws: EmbeddingRuntime.CanaryMismatch.self) {
            try await rejecting.load(
                models: models,
                lockDirectory: lock,
                textCanaries: textCanaries,
                imageCanary: wrong
            )
        }
        // The rejected load releases the models and the inference lease.
        await #expect(throws: SuwopError.self) {
            try await rejecting.embedding(patches: canary.patches, tokens: canary.tokens)
        }
        try await rejecting.load(models: models, lockDirectory: lock, textCanaries: textCanaries, imageCanary: canary)
        await rejecting.close()
    }
}

@Test(.enabled(if: modelsRunnable)) func textCanaryGatesReadinessAndARejectedVisionUpgradeKeepsText() async throws {
    try await withStore { store, root in
        let spec = try await store.inferenceSpec(dimensions: 256)
        let texts = try await store.textEmbeddingCanaries(spec)
        let text = try #require(texts.first)
        let image = try await store.embeddingCanary(spec)
        let lock = root.appendingPathComponent("lock")
        let badText = TextEmbeddingCanary(
            tokens: text.tokens, expected: text.expected.map { -$0 }, minimumCosine: text.minimumCosine
        )
        let badImage = EmbeddingCanary(
            patches: image.patches,
            tokens: image.tokens,
            expected: image.expected.map { -$0 },
            minimumCosine: image.minimumCosine
        )
        let runtime = EmbeddingRuntime()
        await #expect(throws: EmbeddingRuntime.CanaryMismatch.self) {
            try await runtime.load(models: models, lockDirectory: lock, textCanaries: [badText])
        }
        await #expect(throws: SuwopError.self) { try await runtime.embedding(tokens: text.tokens) }
        try await runtime.load(models: models, lockDirectory: lock, textCanaries: texts)
        let before = try await runtime.embedding(tokens: text.tokens)
        #expect(text.cosine(before) > 0.999)
        await #expect(throws: SuwopError.self) {
            try await runtime.embedding(patches: image.patches, tokens: image.tokens)
        }
        await #expect(throws: EmbeddingRuntime.CanaryMismatch.self) {
            try await runtime.load(models: models, lockDirectory: lock, textCanaries: texts, imageCanary: badImage)
        }
        #expect(try await runtime.embedding(tokens: text.tokens) == before)
        await #expect(throws: SuwopError.self) {
            try await runtime.embedding(patches: image.patches, tokens: image.tokens)
        }
        try await runtime.load(models: models, lockDirectory: lock, textCanaries: texts, imageCanary: image)
        #expect(try await runtime.embedding(tokens: text.tokens) == before)
        let imageVector = try await runtime.embedding(patches: image.patches, tokens: image.tokens)
        #expect(image.accepts(imageVector))
        await runtime.close()
    }
}
