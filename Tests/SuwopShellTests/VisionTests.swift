import Testing

/// Vision fails reads that start together before its models are prepared.
@Suite(.serialized) enum VisionTests {
    struct PhotoInsightTests {}
    struct PhotoTextReaderTests {}
    struct SceneClassifierTests {}
}
