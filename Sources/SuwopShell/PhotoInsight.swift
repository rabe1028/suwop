#if canImport(Vision)
    import CoreGraphics
    import Vision

    /// Turns one decoded picture into the findings that the catalog keeps.
    public enum PhotoInsight {
        public static func text(_ image: CGImage) async throws -> InsightOutcome {
            try await outcome(PhotoTextReader.read(image))
        }

        public static func scene(_ image: CGImage) async throws -> InsightOutcome {
            let found = try await SceneClassifier.labels(image)
            return try await outcome(found, hasQRCode: QRCodeDetector.finds(image))
        }

        static func outcome(_ text: PhotoText) -> InsightOutcome {
            guard case let .lines(lines, _) = text else { return .text(.init(text: "")) }
            return .text(.init(text: lines.map(\.text).joined(separator: "\n")))
        }

        static func outcome(_ found: [VisionLabel], hasQRCode: Bool) -> InsightOutcome {
            var labels = Set(found.compactMap { utilities[$0.identifier] })
            if hasQRCode {
                labels.insert(.qrCodes)
            }
            var seen: Set<String> = []
            return .scene(.init(
                labels: SceneLabel.allCases.filter(labels.contains),
                words: found.flatMap(\.searchNames).filter { seen.insert($0).inserted }
            ))
        }

        static let utilities: [String: SceneLabel] = [
            "document": .documents,
            "printed_page": .documents,
            "receipt": .receipts,
            "handwriting": .handwriting,
            "illustrations": .illustrations,
        ]
    }

    /// Only tells whether there is a code. Its content can be a password or a ticket, so it is never read out.
    enum QRCodeDetector {
        static func finds(_ image: CGImage) async throws -> Bool {
            try Task.checkCancellation()
            guard try !ImageContent.isEmpty(image) else { return false }
            var request = DetectBarcodesRequest()
            request.symbologies = [.qr, .microQR]
            return try await VisionFailure.hidingDetails { [request] in
                try await !request.perform(on: image).isEmpty
            }
        }
    }
#endif
