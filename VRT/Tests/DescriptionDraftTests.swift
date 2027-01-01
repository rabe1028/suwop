import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class DescriptionDraftTests: XCTestCase {
    func testAnUnchangedTextIsNotSent() {
        var draft = DescriptionDraft(current: "before")
        XCTAssertEqual(draft.text, "before")
        XCTAssertNil(draft.change)
        draft.text = "after"
        XCTAssertEqual(draft.change, "after")
        draft.saved("after")
        XCTAssertNil(draft.change)
        draft.text = ""
        XCTAssertEqual(draft.change, "")
    }

    func testATextThatArrivesLaterKeepsWhatWasTyped() {
        var untouched = DescriptionDraft(current: "before")
        untouched.follow("elsewhere")
        XCTAssertEqual(untouched.text, "elsewhere")
        var typed = DescriptionDraft(current: "before")
        typed.text = "typed"
        typed.follow("elsewhere")
        XCTAssertEqual(typed.change, "typed")
    }

    func testAnUndoneTextLeavesTheFieldWhicheverNewsComesFirst() {
        for detailComesFirst in [true, false] {
            var drafts = DescriptionDrafts(source(.immich, draft: "before"))
            drafts.provider.text = "saved"
            drafts.provider.saved("saved")
            drafts.provider.text = "saved and more"
            if detailComesFirst {
                drafts.follow(source(.immich, draft: "before"))
                drafts.discard()
            } else {
                drafts.discard()
                drafts.follow(source(.immich, draft: "before"))
            }
            XCTAssertEqual(drafts.selected.text, "before")
            XCTAssertNil(drafts.selected.change)
        }
    }

    func testAnUnseenImmichTextCannotBeReplaced() {
        for issue in [DescriptionIssue.unread, .varies, .truncated] {
            var drafts = DescriptionDrafts(source(.immich, issue: issue))
            XCTAssertNil(drafts.selected.current)
            XCTAssertEqual(drafts.issue, issue)
            drafts.selected.text = "typed"
            XCTAssertNil(drafts.edit(for: target(.immich)))
        }
    }

    func testAPhotoWhoseTextsMayNotBeShownCannotBeEdited() async throws {
        let library = try await DatedLibrary([0])
        let viewer = try await ViewerPhotos(ViewerRequest(library.tile(0)))
        for provider in [Provider.apple, .immich] {
            let target = target(provider)
            let other = PhotoDescription(appDescription: "other", caption: "other", draft: "other", target: "other")
            library.model.details[viewer] = SuwopShell.PhotoInfo(
                description: "", descriptions: [other], id: 1, metadataTargets: [target], presence: .both
            )
            let source = try XCTUnwrap(library.model.descriptionSource(of: target))
            XCTAssertNil(source.provider)
            XCTAssertNil(source.app)
            for place in [DescriptionPlace.provider, .app] {
                var drafts = library.model.descriptionDrafts(of: target)
                drafts.place = place
                XCTAssertNil(drafts.selected.current)
                XCTAssertNotNil(drafts.obstacle)
                XCTAssertFalse(drafts.canRead)
                drafts.selected.text = "typed"
                XCTAssertNil(drafts.selected.change)
                XCTAssertNil(drafts.edit(for: target))
            }
        }
    }

    func testTheBeginningOfALongTextIsNeverTheStartOfAnEdit() {
        for provider in [Provider.apple, .immich] {
            var drafts = DescriptionDrafts(source(provider, caption: "begin", draft: "begin", issue: .truncated))
            drafts.place = .provider
            XCTAssertEqual(drafts.selected.text, "")
            XCTAssertNil(drafts.selected.current)
            XCTAssertTrue(drafts.canRead)
            drafts.selected.text = "begin and more"
            XCTAssertNil(drafts.edit(for: target(provider)))
            drafts.discard()

            drafts.finishedReading()
            drafts.follow(source(provider, caption: "begin and end", draft: "begin and end"))
            XCTAssertNil(drafts.obstacle)
            XCTAssertFalse(drafts.isTooLong)
            XCTAssertEqual(drafts.selected.text, "begin and end")
            drafts.selected.text = "short"
            XCTAssertNotNil(drafts.edit(for: target(provider)))
        }
    }

    func testATextThatIsStillCutAfterReadingSaysWhyItCannotBeEdited() throws {
        let cut = source(.immich, caption: "begin", issue: .truncated)
        var drafts = DescriptionDrafts(cut)
        XCTAssertFalse(try XCTUnwrap(drafts.obstacle).contains("16 KiB"))
        drafts.finishedReading()
        drafts.follow(cut)
        XCTAssertTrue(try XCTUnwrap(drafts.obstacle).contains("16 KiB"))
        XCTAssertNil(drafts.edit(for: target(.immich)))
    }

    func testARescanThatCutsTheTextAgainKeepsWhatWasTyped() {
        let full = source(.immich, draft: "begin and end")
        var drafts = DescriptionDrafts(full)
        drafts.selected.text = "typed"
        drafts.follow(source(.immich, caption: "begin", issue: .truncated))
        XCTAssertNil(drafts.edit(for: target(.immich)))
        drafts.follow(full)
        XCTAssertEqual(drafts.selected.change, "typed")
        XCTAssertFalse(drafts.selected.isOvertaken)
    }

    func testATextThatChangedUnderTheEditorIsPointedOut() {
        var draft = DescriptionDraft(current: "before")
        draft.follow("elsewhere")
        XCTAssertFalse(draft.isOvertaken)
        draft.text = "typed"
        draft.follow("again")
        XCTAssertTrue(draft.isOvertaken)
        XCTAssertEqual(draft.current, "again")
        draft.follow("typed")
        XCTAssertFalse(draft.isOvertaken)
        XCTAssertNil(draft.change)
    }

    func testAppleKeepsTheCaptionAndTheTextOfThisAppApart() throws {
        var drafts = DescriptionDrafts(source(.apple, caption: "caption", app: "mine"))
        XCTAssertEqual(drafts.place, .provider)
        XCTAssertEqual(drafts.selected.text, "caption")
        drafts.selected.text = "new caption"
        guard case let .caption(caption) = try XCTUnwrap(drafts.edit(for: target(.apple))) else {
            return XCTFail("The caption belongs to Photos")
        }
        XCTAssertEqual(caption.text, "new caption")
        drafts.place = .app
        XCTAssertNil(drafts.edit(for: target(.apple)))
        drafts.selected.text = "new note"
        guard case let .description(note) = try XCTUnwrap(drafts.edit(for: target(.apple))) else {
            return XCTFail("The note stays in this app")
        }
        XCTAssertEqual(note.text, "new note")
        XCTAssertEqual(drafts.provider.text, "new caption")
    }

    func testTheTextOfThisAppReachesPhotosOnlyOnRequest() {
        var drafts = DescriptionDrafts(source(.apple, caption: "", app: "mine"))
        XCTAssertEqual(drafts.captionSuggestion, "mine")
        XCTAssertNil(drafts.edit(for: target(.apple)))
        drafts.provider.text = "mine"
        XCTAssertNil(drafts.captionSuggestion)
        XCTAssertNotNil(drafts.edit(for: target(.apple)))
    }

    func testAnUnreadCaptionStillAllowsATextInThisApp() {
        let drafts = DescriptionDrafts(source(.apple, issue: .unread))
        XCTAssertEqual(drafts.place, .app)
        XCTAssertEqual(drafts.selected.current, "")
        XCTAssertNil(drafts.provider.current)
        XCTAssertNil(drafts.captionSuggestion)
    }

    private func source(
        _ provider: Provider,
        caption: String? = nil,
        app: String? = nil,
        draft: String? = nil,
        issue: DescriptionIssue? = nil
    ) -> DescriptionSource {
        DescriptionSource(target(provider), in: [
            .init(appDescription: app, caption: caption, draft: draft, issue: issue, target: "target"),
        ])
    }

    private func target(_ provider: Provider) -> MetadataTarget {
        MetadataTarget(
            canRemoveLocation: true,
            datesVary: false,
            id: "target",
            keys: [AssetKey(provider: provider, scope: "library", assetID: "photo")],
            locationsVary: false,
            provider: provider
        )
    }
}
