@testable import SuwopShell
import Testing

/// Vision fails reads that start together before its models are prepared.
@Suite(.serialized) enum VisionTests {
    struct PhotoInsightTests {}
    struct PhotoTextReaderTests {}
    struct SceneClassifierTests {}

    /// Accurate text recognition fails on every compute device of a virtual Mac, which has no Neural Engine.
    static let readsText = EmbeddingRuntime.hasNeuralEngine
}
