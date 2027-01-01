import CoreGraphics
import Foundation
@testable import SuwopShell
import Testing

extension VisionTests.SceneClassifierTests {
    private func appScreen() throws -> CGImage {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent()
        return try PreviewDecoder.image(
            Data(contentsOf: root.appendingPathComponent("VRT/Baselines/connection.png")),
            edge: 1024
        )
    }

    @Test func everyTranslatedIdentifierExistsInVision() {
        let unknown = Set(SceneLabelNames.japanese.keys).subtracting(SceneClassifier.supportedIdentifiers)
        #expect(unknown.isEmpty)
        #expect(SceneLabelNames.japanese.values.allSatisfy { !$0.isEmpty && !$0.contains("") })
    }

    @Test func aPictureOfAnAppIsAScreenshot() async throws {
        let labels = try await SceneClassifier.labels(appScreen())
        #expect(labels.contains { $0.identifier == "screenshot" })
        #expect(labels.map(\.confidence) == labels.map(\.confidence).sorted(by: >))
    }

    @Test func theLimitsApplyToAPicture() async throws {
        let image = try appScreen()
        let all = try await SceneClassifier.labels(
            image,
            limits: SceneLimits(precision: 0, minimumRecall: 0, labels: 5000)
        )
        let precise = try await SceneClassifier.labels(image, limits: SceneLimits(labels: 5000))
        #expect(!precise.isEmpty)
        #expect(precise.count < all.count)
        #expect(try await SceneClassifier.labels(image, limits: SceneLimits(labels: 1)) == Array(precise.prefix(1)))
    }

    @Test func aBlankPictureHasNoLabels() async throws {
        #expect(try await SceneClassifier.labels(DrawnPicture(gray: 0.4).image()).isEmpty)
    }

    @Test func labelsAreSearchedInJapaneseWhenTranslated() {
        #expect(VisionLabel(identifier: "receipt", confidence: 1).searchNames == ["レシート", "領収書"])
        #expect(VisionLabel(identifier: "raw_glass", confidence: 1).searchNames == ["raw_glass"])
    }

    @Test func theStrongestLabelsAreKeptInAStableOrder() {
        let found = [("b", 0.5), ("c", 0.9), ("a", 0.5)].map { VisionLabel(identifier: $0.0, confidence: $0.1) }
        #expect(SceneLimits(labels: 2).strongest(found).map(\.identifier) == ["c", "a"])
    }
}
