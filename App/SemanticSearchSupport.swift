import SuwopShell

extension SemanticSearchModel {
    static func connected(
        to shell: AppleShell,
        library: LibraryModel
    ) -> SemanticSearchModel {
        let search = SemanticSearchModel(store: shell.localStore) { [weak library] job in
            // Immich photos need the stored connection and the session refresh establishes.
            await library?.untilSettled()
            try Task.checkCancellation()
            let immich = library?.view?.immichConnections.first { $0.scope == job.asset.key.scope }
            return try await shell.embeddingImage(job, immich: immich)
        }
        search.library = library
        shell.catalogChanged = { [weak search] in search?.wake() }
        #if os(iOS)
            search.requestBackgroundTime = { BackgroundAnalysis.schedule() }
        #endif
        Task { await search.restore() }
        return search
    }

    enum ModelReadiness {
        case unloaded, text, vision

        func satisfies(_ requirement: Self) -> Bool {
            self == .vision || self == requirement
        }
    }

    static func prepareBundledRuntime(
        _ runtime: EmbeddingRuntime, store: LocalStore, dimensions: UInt32, requirement: ModelReadiness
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

    /// A committed final shard can have zero queued vectors before the next worker
    /// transaction publishes it. Follow the durable generation state through that gap.
    static func waitForPublication(
        snapshot: @MainActor () async -> AnalysisStatus?,
        suspended: @MainActor () -> Bool
    ) async throws {
        while !suspended() {
            try Task.checkCancellation()
            guard let status = await snapshot(), status.state == "building", status.error == nil,
                  status.awaitingEmbeddings == 0 else { return }
            try await Task.sleep(for: .milliseconds(250))
        }
    }
}

extension SemanticSearchModel {
    func semanticHits(_ key: String, vector: [Float]) async throws -> [SemanticHit] {
        guard let query = library?.query else { throw CancellationError() }
        return try await query.semanticHits(.init(limit: 20, modelKey: key, vector: vector.map(Double.init)))
    }
}
