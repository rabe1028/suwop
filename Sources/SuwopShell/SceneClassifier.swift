#if canImport(Vision)
    import CoreGraphics
    import Foundation
    import Vision

    public struct VisionLabel: Equatable, Sendable {
        public let identifier: String
        public let confidence: Float

        public init(identifier: String, confidence: Float) {
            self.identifier = identifier
            self.confidence = confidence
        }

        public var searchNames: [String] {
            SceneLabelNames.japanese[identifier] ?? [identifier]
        }
    }

    public struct SceneLimits: Sendable {
        public let precision: Float
        public let minimumRecall: Float
        public let labels: Int

        public init(precision: Float = 0.9, minimumRecall: Float = 0.01, labels: Int = 20) {
            self.precision = precision
            self.minimumRecall = minimumRecall
            self.labels = labels
        }

        func strongest(_ found: [VisionLabel]) -> [VisionLabel] {
            Array(found.sorted { ($1.confidence, $0.identifier) < ($0.confidence, $1.identifier) }.prefix(labels))
        }

        fileprivate func accepts(_ observation: ClassificationObservation) -> Bool {
            observation.hasMinimumRecall(minimumRecall, forPrecision: precision)
        }
    }

    public enum SceneClassifier {
        public static func labels(_ image: CGImage, limits: SceneLimits = SceneLimits()) async throws -> [VisionLabel] {
            try Task.checkCancellation()
            guard try !ImageContent.isEmpty(image) else { return [] }
            let observations = try await VisionFailure.hidingDetails {
                try await ClassifyImageRequest(.revision2).perform(on: image)
            }
            return limits.strongest(observations.filter(limits.accepts).map {
                VisionLabel(identifier: $0.identifier, confidence: $0.confidence)
            })
        }

        static var supportedIdentifiers: Set<String> {
            Set(ClassifyImageRequest(.revision2).supportedIdentifiers)
        }
    }
#endif
