import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoLabelsTests: XCTestCase {
    func testAnUnreadCopyLeavesTheLabelsUnknown() {
        for copies in [[], [nil], [AssetMetadata(keywords: ["海"], rating: 3), nil]] as [[AssetMetadata?]] {
            let labels = PhotoLabels(copies: copies)
            XCTAssertFalse(labels.isKnown)
            XCTAssertNil(labels.keywords)
        }
        XCTAssertEqual(PhotoLabels(copies: [AssetMetadata(keywords: [], rating: 0)]).rating, 0)
    }

    func testCopiesThatDifferAreCalledSo() {
        let labels = PhotoLabels(copies: [
            AssetMetadata(keywords: ["海"], rating: 3), AssetMetadata(keywords: ["海", "山"], rating: 4),
        ])
        XCTAssertNil(labels.rating)
        XCTAssertTrue(labels.ratingsVary && labels.keywordsVary)
        XCTAssertEqual(labels.keywords.map(Set.init), ["海", "山"])
    }

    func testADraftNamesOnlyTheWordsThatChange() {
        var draft = KeywordDraft(saved: ["海", "山"])
        XCTAssertNil(draft.change)
        draft.add(" 旅行、海,空 ")
        draft.remove("山")
        XCTAssertEqual(draft.words, ["海", "旅行", "空"])
        XCTAssertEqual(draft.change?.add, ["旅行", "空"])
        XCTAssertEqual(draft.change?.remove, ["山"])
        draft.add("山")
        draft.remove("旅行")
        draft.remove("空")
        XCTAssertNil(draft.change)
    }

    func testADraftKeepsTypedWordsWhenTheStorageChanges() {
        var draft = KeywordDraft(saved: ["海"])
        draft.add("山")
        draft.remove("海")
        draft.follow(["海", "外部"])
        XCTAssertEqual(draft.words, ["外部", "山"])
        draft.follow(["外部", "山"])
        XCTAssertEqual(draft.words, ["外部", "山"])
        XCTAssertNil(draft.change)
    }
}
