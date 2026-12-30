import CoreImage.CIFilterBuiltins
import Foundation
@testable import SuwopShell
import Testing

extension VisionTests.PhotoInsightTests {
    private static let codeContent = "PRIVATE-TICKET-4821"

    private func pictureWithQRCode() throws -> CGImage {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(Self.codeContent.utf8)
        let output = try #require(filter.outputImage?.transformed(by: .init(scaleX: 14, y: 14)))
        let code = try #require(CIContext().createCGImage(output, from: output.extent))
        let picture = try DrawnPicture()
        picture.context.draw(code, in: CGRect(x: 300, y: 200, width: code.width, height: code.height))
        return try picture.image()
    }

    @Test func linesAreJoinedInOrderAndTheLackOfTextIsKept() {
        let lines = [PhotoTextLine(text: "領収書", confidence: 1), PhotoTextLine(text: "合計", confidence: 1)]
        #expect(PhotoInsight.outcome(.lines(lines, truncated: false)).keptText() == "領収書\n合計")
        #expect(PhotoInsight.outcome(.noText).keptText()?.isEmpty == true)
        #expect(PhotoInsight.outcome(.emptyImage).keptText()?.isEmpty == true)
    }

    @Test(arguments: [
        ("document", SceneLabel.documents), ("printed_page", .documents), ("receipt", .receipts),
        ("handwriting", .handwriting), ("illustrations", .illustrations),
    ])
    func aUtilitySceneGetsItsLabel(identifier: String, label: SceneLabel) {
        let found = [VisionLabel(identifier: identifier, confidence: 0.95)]
        #expect(PhotoInsight.outcome(found, hasQRCode: false).keptScene()?.labels == [label])
    }

    @Test func anOrdinarySceneIsOnlyWords() throws {
        let found = [VisionLabel(identifier: "beach", confidence: 0.95)]
        let scene = try #require(PhotoInsight.outcome(found, hasQRCode: false).keptScene())
        #expect(scene.labels.isEmpty)
        #expect(scene.words.contains("海岸"))
        #expect(Set(scene.words).count == scene.words.count)
    }

    @Test func aQRCodeLeavesAMarkWithoutItsContent() async throws {
        let outcome = try await PhotoInsight.scene(pictureWithQRCode())
        #expect(outcome.keptScene()?.labels.contains(.qrCodes) == true)
        let stored = try #require(String(bytes: JSONEncoder().encode(outcome), encoding: .utf8))
        #expect(!stored.contains(Self.codeContent))

        let picture = try DrawnPicture()
        picture.write(["QR コードなし"])
        let plain = try await PhotoInsight.scene(picture.image())
        #expect(plain.keptScene()?.labels.contains(.qrCodes) == false)
    }

    @Test(.enabled(if: VisionTests.readsText)) func theTextOfAPictureIsRead() async throws {
        let picture = try DrawnPicture()
        picture.write(["領収書", "Blue Bottle Coffee"])
        #expect(try await PhotoInsight.text(picture.image()).keptText() == "領収書\nBlue Bottle Coffee")
    }

    @Test func whatAPictureShowsIsKeptAndFound() async throws {
        let library = try await InsightLibrary(photos: ["receipt", "beach"])
        defer { library.remove() }
        let page = try await library.store.pendingInsights(.text, version: 1)
        #expect(Set(page.assets.map(\.key.assetID)) == ["receipt", "beach"])
        #expect(try await library.found(as: .receipts).isEmpty)

        let lines = ["領収書", "Blue Bottle Coffee"].map { PhotoTextLine(text: $0, confidence: 1) }
        let text = PhotoInsight.outcome(.lines(lines, truncated: false))
        let scene = PhotoInsight.outcome([VisionLabel(identifier: "receipt", confidence: 0.95)], hasQRCode: false)
        let results = page.assets.flatMap { asset in
            let outcomes = asset.key.assetID == "receipt" ? [text, scene] : [PhotoInsight.outcome(.noText)]
            return outcomes.map { library.result($0, for: asset) }
        }
        let saved = try await library.store.submitInsights(results, version: 1)
        #expect(saved.saved == 3)
        #expect(try await library.found(as: .receipts) == ["receipt"])
        #expect(try await library.hasText("receipt"))
        #expect(try await !library.hasText("beach"))
        #expect(try await library.store.pendingInsights(.text, version: 1).assets.isEmpty)
        #expect(try await library.store.insightProgress(.text, version: 1).done == 2)
    }

    @Test func hiddenAndProtectedPhotosAreNeitherOfferedNorKept() async throws {
        let library = try await InsightLibrary(photos: ["shown", "hidden", "protected"], hidden: ["hidden"])
        defer { library.remove() }
        let before = try await library.store.pendingInsights(.scene, version: 1)
        #expect(Set(before.assets.map(\.key.assetID)) == ["shown", "protected"])
        try await library.protect("protected")

        for kind in [InsightKind.text, .scene] {
            let page = try await library.store.pendingInsights(kind, version: 1)
            #expect(page.assets.map(\.key.assetID) == ["shown"])
        }
        let late = before.assets.map {
            library.result(.scene(.init(labels: [.documents], words: ["書類"])), for: $0)
        }
        let receipt = try await library.store.submitInsights(late, version: 1)
        #expect(receipt.saved == 1)
        #expect(receipt.stale == 1)
        #expect(try await library.found(as: .documents) == ["shown"])
    }

    @Test func aFailureWaitsForTheUserToAskAgain() async throws {
        let library = try await InsightLibrary(photos: ["one"])
        defer { library.remove() }
        let asset = try #require(try await library.store.pendingInsights(.scene, version: 1).assets.first)
        let failure = InsightOutcome.failed(.init(kind: .scene, reason: "読めません"))
        _ = try await library.store.submitInsights([library.result(failure, for: asset)], version: 1)
        #expect(try await library.store.pendingInsights(.scene, version: 1).assets.isEmpty)
        #expect(try await library.store.insightProgress(.scene, version: 1).failed == 1)
        try await library.store.retryFailedInsights(.scene)
        #expect(try await library.store.pendingInsights(.scene, version: 1).assets.count == 1)
    }
}

private extension InsightOutcome {
    func keptText() -> String? {
        guard case let .text(kept) = self else { return nil }
        return kept.text
    }

    func keptScene() -> InsightOutcomeSceneData? {
        guard case let .scene(kept) = self else { return nil }
        return kept
    }
}
