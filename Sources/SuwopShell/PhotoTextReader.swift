#if canImport(Vision)
    import CoreGraphics
    import Foundation
    import Vision

    public struct PhotoTextLine: Equatable, Sendable {
        public let text: String
        public let confidence: Float

        public init(text: String, confidence: Float) {
            self.text = text
            self.confidence = confidence
        }
    }

    public enum PhotoText: Equatable, Sendable {
        case emptyImage
        case noText
        case lines([PhotoTextLine], truncated: Bool)
    }

    public struct PhotoTextLimits: Sendable {
        public let minimumConfidence: Float
        public let lines: Int
        public let characters: Int

        public init(minimumConfidence: Float = 0.5, lines: Int = 200, characters: Int = 4000) {
            self.minimumConfidence = minimumConfidence
            self.lines = lines
            self.characters = characters
        }

        func keep(_ found: [PhotoTextLine]) -> PhotoText {
            let readable = found.compactMap(readable)
            var kept: [PhotoTextLine] = []
            var room = characters
            for line in readable.prefix(lines) where room > 0 {
                let text = String(line.text.prefix(room))
                kept.append(PhotoTextLine(text: text, confidence: line.confidence))
                room -= text.count
            }
            let truncated = kept.count < readable.count || kept.last?.text != readable.last?.text
            return readable.isEmpty ? .noText : .lines(kept, truncated: truncated)
        }

        private func readable(_ line: PhotoTextLine) -> PhotoTextLine? {
            let text = line.text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard line.confidence >= minimumConfidence, !text.isEmpty else { return nil }
            return PhotoTextLine(text: text, confidence: line.confidence)
        }
    }

    public enum PhotoTextReader {
        public static func read(
            _ image: CGImage,
            limits: PhotoTextLimits = PhotoTextLimits()
        ) async throws -> PhotoText {
            try Task.checkCancellation()
            guard try !ImageContent.isEmpty(image) else { return .emptyImage }
            let observations = try await VisionFailure.hidingDetails { try await request.perform(on: image) }
            return limits.keep(observations.compactMap { observation in
                observation.topCandidates(1).first.map {
                    PhotoTextLine(text: $0.string, confidence: $0.confidence)
                }
            })
        }

        private static var request: RecognizeTextRequest {
            var request = RecognizeTextRequest(.revision3)
            request.recognitionLevel = .accurate
            request.automaticallyDetectsLanguage = false
            request.recognitionLanguages = ["ja-JP", "en-US"].map(Locale.Language.init(identifier:))
            request.usesLanguageCorrection = true
            return request
        }
    }
#endif
