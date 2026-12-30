import CoreGraphics
import Foundation
@testable import SuwopShell
import Testing

extension VisionTests.PhotoTextReaderTests {
    private func page(_ lines: [String]) throws -> CGImage {
        let picture = try DrawnPicture()
        picture.write(lines)
        return try picture.image()
    }

    @Test(.enabled(if: VisionTests.readsText)) func readsJapaneseAndEnglish() async throws {
        let image = try page(["東京都の天気予報", "Kyoto Station 2026", "領収書 合計"])
        guard case let .lines(lines, truncated) = try await PhotoTextReader.read(image) else {
            Issue.record("文字を読めませんでした")
            return
        }
        let text = lines.map(\.text).joined(separator: "\n")
        #expect(text.contains("東京都の天気予報"))
        #expect(text.contains("Kyoto Station 2026"))
        #expect(text.contains("領収書"))
        #expect(!truncated)
    }

    @Test(.enabled(if: VisionTests.readsText)) func aPictureWithoutLettersHasNoText() async throws {
        let picture = try DrawnPicture(gray: 0.7)
        picture.context.setFillColor(red: 0.2, green: 0.5, blue: 0.3, alpha: 1)
        picture.context.fillEllipse(in: CGRect(x: 200, y: 150, width: 600, height: 450))
        #expect(try await PhotoTextReader.read(picture.image()) == .noText)
    }

    @Test func aBlankOrTinyPictureIsNotMistakenForOneWithoutText() async throws {
        #expect(try await PhotoTextReader.read(DrawnPicture(gray: 0.4).image()) == .emptyImage)
        #expect(try await PhotoTextReader.read(DrawnPicture(width: 2, height: 200).image()) == .emptyImage)
    }

    @Test(.enabled(if: VisionTests.readsText)) func theLimitsApplyToTextReadFromAPicture() async throws {
        let image = try page(["Alpha station", "Bravo station", "Charlie station"])
        guard case let .lines(lines, truncated) = try await PhotoTextReader.read(
            image,
            limits: PhotoTextLimits(lines: 2)
        )
        else {
            Issue.record("文字を読めませんでした")
            return
        }
        #expect(lines.count == 2)
        #expect(truncated)
        #expect(try await PhotoTextReader.read(image, limits: PhotoTextLimits(minimumConfidence: 1.1)) == .noText)
    }

    @Test func aCancelledReadIsNotAFailure() async throws {
        let image = try page(["Alpha station"])
        let reading = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await PhotoTextReader.read(image)
        }
        await #expect(throws: CancellationError.self) { try await reading.value }
    }

    @Test func aFailureOfVisionKeepsItsDetailsPrivate() async {
        struct Leaky: Error {
            let text = "IMG_0001"
        }
        await #expect(throws: SuwopError.self) {
            try await VisionFailure.hidingDetails { throw Leaky() }
        }
    }
}

struct PhotoTextLimitsTests {
    private func line(_ text: String, _ confidence: Float = 1) -> PhotoTextLine {
        PhotoTextLine(text: text, confidence: confidence)
    }

    @Test func dropsOnlyLinesBelowTheConfidence() {
        let limits = PhotoTextLimits(minimumConfidence: 0.5)
        #expect(limits.keep([line("a", 0.49), line("b", 0.5), line("  ", 1)]) == .lines(
            [line("b", 0.5)],
            truncated: false
        ))
        #expect(limits.keep([line("a", 0.3)]) == .noText)
        #expect(limits.keep([]) == .noText)
    }

    @Test func stopsAtTheNumberOfLines() {
        let limits = PhotoTextLimits(lines: 2)
        #expect(limits.keep([line("a"), line("b")]) == .lines([line("a"), line("b")], truncated: false))
        #expect(limits.keep([line("a"), line("b"), line("c")]) == .lines([line("a"), line("b")], truncated: true))
    }

    @Test func cutsTheLineThatCrossesTheNumberOfCharacters() {
        let limits = PhotoTextLimits(characters: 5)
        #expect(limits.keep([line("日本語"), line("英語")]) == .lines([line("日本語"), line("英語")], truncated: false))
        #expect(limits.keep([line("日本語"), line("英語版")]) == .lines([line("日本語"), line("英語")], truncated: true))
        #expect(limits.keep([line("日本語版だ"), line("英")]) == .lines([line("日本語版だ")], truncated: true))
    }
}
