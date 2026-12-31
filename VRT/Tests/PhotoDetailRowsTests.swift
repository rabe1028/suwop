import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoDetailRowsTests: XCTestCase {
    func testAPhotoWithoutFactsAddsNoRows() {
        XCTAssertEqual(rows([nil, AssetMetadata()]), [:])
        XCTAssertEqual(rows([AssetMetadata(isEdited: false, kinds: [.photos, .live], people: [])]), [:])
    }

    func testKnownFactsAreShownInWords() {
        let found = rows([
            AssetMetadata(
                aperture: 1.8,
                cameraMake: "Apple",
                cameraModel: "Apple iPhone",
                exposureTime: 1.0 / 125,
                focalLength: 26,
                height: 3024,
                isEdited: true,
                iso: 100,
                kinds: [.hdr],
                lens: "Main Camera",
                people: [AssetPerson(id: "1", name: "花子"), AssetPerson(id: "2", name: "")],
                width: 4032
            ),
        ])
        XCTAssertEqual(found, [
            "kinds": "HDR、編集済み",
            "size": "4032 × 3024（12.2 MP）",
            "camera": "Apple iPhone",
            "lens": "Main Camera",
            "exposure": "26 mm・ƒ/1.8・1/125秒・ISO 100",
            "people": "花子",
        ])
    }

    func testAnotherCopyFillsWhatTheFirstOneLacks() {
        let found = rows([
            AssetMetadata(exposureTime: 2.5, kinds: [.hdr]),
            AssetMetadata(cameraMake: "Generated", cameraModel: "One", exposureTime: 1, kinds: [.hdr, .panoramas]),
        ])
        XCTAssertEqual(found, ["kinds": "HDR、パノラマ", "camera": "Generated One", "exposure": "2.5秒"])
    }

    func testTheAddedDateIsShownOnlyWhenKnown() {
        XCTAssertNotNil(rows([AssetMetadata(addedAt: Date(timeIntervalSince1970: 0))])["added"])
    }

    func testEveryDistinctDescriptionIsShownOnce() {
        XCTAssertEqual(text([known("海"), known("海"), nil], notes: ["メモ"]), "海\nメモ")
        XCTAssertEqual(text([known("海"), known("山")], notes: []), "海\n山")
        XCTAssertEqual(text([known("海")], notes: ["海"]), "海")
        XCTAssertEqual(text([known(" "), nil], notes: []), "")
    }

    func testACutCaptionLooksUnfinished() {
        XCTAssertEqual(text([known("長い", cut: true)], notes: []), "長い…")
    }

    private func known(_ caption: String, cut: Bool = false) -> AssetMetadata {
        AssetMetadata(caption: caption, captionTruncated: cut ? true : nil)
    }

    private func text(_ copies: [AssetMetadata?], notes: [String]) -> String {
        detail(
            copies, descriptions: notes.map { PhotoDescription(appDescription: $0, target: "target") }
        ).shownDescription
    }

    private func rows(_ copies: [AssetMetadata?]) -> [String: String] {
        let rows = PhotoDetailRows(detail(copies), locale: Locale(identifier: "ja_JP")).rows
        return Dictionary(uniqueKeysWithValues: rows.map { ($0.id, $0.value) })
    }

    private func detail(
        _ copies: [AssetMetadata?], descriptions: [PhotoDescription] = []
    ) -> SuwopShell.PhotoInfo {
        SuwopShell.PhotoInfo(
            copies: copies.enumerated().map { index, metadata in
                PhotoCopy(
                    key: AssetKey(provider: .apple, scope: "library", assetID: "\(index)"), metadata: metadata
                )
            },
            description: descriptions.compactMap(\.appDescription).joined(separator: " "),
            descriptions: descriptions,
            id: 1,
            presence: .both
        )
    }
}
