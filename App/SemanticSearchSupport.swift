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
            return try await shell.embeddingImage(job, connection: library?.connection, version: library?.remoteVersion)
        }
        shell.catalogChanged = { [weak search] in search?.wake() }
        #if os(iOS)
            search.requestBackgroundTime = { BackgroundAnalysis.schedule() }
        #endif
        Task { await search.restore() }
        return search
    }

    /// A committed final shard can have zero queued vectors before the next worker
    /// transaction publishes it. Follow the durable generation state through that gap.
    static func waitForPublication(
        snapshot: @MainActor () async -> AnalysisStatus?,
        suspended: @MainActor () -> Bool
    ) async throws {
        while !suspended() {
            try Task.checkCancellation()
            guard let status = await snapshot(), status.state == "building",
                  status.awaitingEmbeddings == 0 else { return }
            try await Task.sleep(for: .milliseconds(250))
        }
    }
}
