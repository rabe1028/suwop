import SuwopShell
import SwiftUI

/// Real search navigation and persisted pause state, without a model download or photo access.
@MainActor struct InteractiveSemanticHost: View {
    @State private var library: LibraryModel?
    @State private var failure: String?

    static let sample = LibrarySnapshot(
        provider: .apple,
        scope: "test",
        assets: [
            StoredAsset(
                appleVisibility: .visible,
                key: AssetKey(provider: .apple, scope: "test", assetID: "one"),
                name: "one.jpg",
                revision: "1"
            ),
        ],
        access: .full,
        scannedAt: Date(timeIntervalSince1970: 0)
    )

    static let sampleEmbedding: [Float] = [1] + Array(repeating: 0, count: 767)
    static let ampleMemory = InferenceMemory(resident: 64 << 20, available: 2048 << 20, pressure: false)

    static func publishSampleVector(store: LocalStore, key: String) async throws {
        guard let job = try await store.pending(modelKey: key).first else {
            throw SuwopError("Missing sample photo")
        }
        let vector = try await store.projectEmbedding(sampleEmbedding, dimensions: 256)
        try await store.submit(modelKey: key, embeddings: [.init(jobId: job.id, vector: vector.map(Double.init))])
        try await SemanticSearchModel.waitForPublication(snapshot: {
            try? await store.status().first
        }, suspended: { false })
        guard try await store.status().first?.activeGeneration != nil else {
            throw SuwopError("Missing published sample index")
        }
    }

    var body: some View {
        Group {
            if let library {
                GalleryView(model: library)
            } else if let failure {
                Text(failure)
            } else {
                ProgressView()
            }
        }.task {
            guard library == nil else { return }
            do {
                let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
                let store = try LocalStore(root: root)
                let failedPhoto = VRTLaunch.arguments.contains("--semantic-failure")
                let slowWarmup = VRTLaunch.arguments.contains("--semantic-warmup")
                let runtime = try RustRuntime(root: root)
                _ = try await runtime.update(.object(["type": .string("initialize"), "scope": .string("test")]))
                if failedPhoto || slowWarmup {
                    try await FixtureCatalog.scan(runtime, snapshot: Self.sample)
                }
                let configured = try await store.configureInference(dimensions: 256, budget: 1536 << 20)
                if slowWarmup {
                    try await Self.publishSampleVector(store: store, key: configured.modelKey)
                } else if failedPhoto, let job = try await store.pending(modelKey: configured.modelKey).first {
                    _ = try await store.failInferenceJob(
                        key: configured.modelKey,
                        jobID: job.id,
                        reason: "この画像を読み込めません。"
                    )
                }
                if !failedPhoto {
                    try await store.pauseInference(key: configured.modelKey)
                }
                if !slowWarmup {
                    try await store.setPaused(true, modelKey: configured.modelKey)
                }
                let search = SemanticSearchModel(
                    store: store,
                    prepareModel: { _ in
                        if slowWarmup {
                            try await Task.sleep(for: .seconds(60))
                        }
                    },
                    measureMemory: { Self.ampleMemory },
                    image: { _ in throw SuwopError("Fixture must not perform image inference") }
                )
                await search.restore()
                let model = LibraryModel(runtime: runtime, semanticSearch: search) { _ in throw CancellationError() }
                try await model.publish(runtime.snapshot())
                library = model
            } catch { failure = error.userFacingMessage }
        }
    }
}
