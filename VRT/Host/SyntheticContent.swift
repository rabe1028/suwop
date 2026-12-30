import Foundation
import SuwopShell

/// Photos ordered by how closely they answer one drawn question. No model is loaded.
@MainActor enum SyntheticContent {
    static func search(
        in store: LocalStore, comparing: @escaping @MainActor () async -> Void = {}
    ) -> SemanticSearchModel {
        SemanticSearchModel(
            store: store,
            prepareModel: { _ in },
            embedQuery: { _ in
                await comparing()
                return InteractiveSemanticHost.sampleEmbedding
            },
            measureMemory: { InteractiveSemanticHost.ampleMemory },
            image: { _ in throw SuwopError("Fixture must not perform image inference") }
        )
    }

    static func index(_ store: LocalStore) async throws {
        let key = try await store.configureInference(dimensions: 256, budget: 1536 << 20).modelKey
        var jobs = try await store.pending(modelKey: key)
        while !jobs.isEmpty {
            try await store.submit(modelKey: key, embeddings: jobs.map { job in
                EmbeddingInput(jobId: job.id, vector: vector(of: job.asset.key))
            })
            jobs = try await store.pending(modelKey: key)
        }
        try await SemanticSearchModel.waitForPublication(snapshot: {
            try? await store.status().first
        }, suspended: { false })
        try await store.pauseInference(key: key)
    }

    private static func vector(of key: AssetKey) -> [Double] {
        let number = Int(key.assetID.dropFirst("photo-".count)) ?? 0
        let angle = Double(number * 37 % 101) / 101 * .pi / 2
        return [cos(angle), sin(angle)] + Array(repeating: 0, count: 254)
    }
}
