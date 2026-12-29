import Foundation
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
    static let unavailableMessage = "この端末またはビルドでは写真の内容検索を利用できません。Neural Engine と同梱モデルが必要です。"

    struct ContentSearch {
        let id: UUID
        let text: String
        let spec: BrowserOptions?
        let reply: CheckedContinuation<[SemanticHit], any Error>
    }

    func semanticHits(
        _ key: String, vector: [Float], within spec: BrowserOptions?
    ) async throws -> [SemanticHit] {
        guard let query = library?.query else { throw CancellationError() }
        return try await query.semanticHits(.init(
            limit: 100, modelKey: key, spec: spec, vector: vector.map(Double.init)
        ))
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
            let reason = String(bytes: error.userFacingMessage.utf8.prefix(480), encoding: .utf8)
                ?? "写真を解析できません。"
            let paused = try await store.failInferenceJob(key: job.modelKey, jobID: job.id, reason: reason)
            await refresh()
            return !paused
        }
    }
}
