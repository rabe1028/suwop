import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class LibraryPreferenceTests: XCTestCase {
    private let suite = "jp.rabe1028.suwop.tests.\(UUID().uuidString)"

    override func tearDown() async throws {
        UserDefaults.standard.removePersistentDomain(forName: suite)
    }

    func testTheOrderAndTheScreenshotsAreRememberedWithoutTheConditions() throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        XCTAssertEqual(LibraryBrowse(rememberedIn: settings), LibraryBrowse())
        LibraryBrowse(
            conditions: [.favorite],
            originalMatch: .noMatch,
            hidesScreenshots: true,
            sort: .addedNewest,
            grouping: .days
        ).remember(in: settings)
        XCTAssertEqual(
            LibraryBrowse(rememberedIn: settings), LibraryBrowse(hidesScreenshots: true, sort: .addedNewest)
        )
        settings.set("random", forKey: "librarySort")
        XCTAssertEqual(LibraryBrowse(rememberedIn: settings).sort, .newest)
    }

    func testOnlyAChoiceInTheLibraryIsRemembered() async throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        let library = try await DatedLibrary([0])
        library.model.show(LibraryBrowse(sort: .oldest))
        XCTAssertNil(settings.string(forKey: "librarySort"))
        library.model.rememberBrowsing(in: settings)
        library.model.show(LibraryBrowse(sort: .name))
        XCTAssertEqual(LibraryBrowse(rememberedIn: settings).sort, .name)
    }

    func testTheRememberedOrderAppliesBeforeTheFirstPhotos() async throws {
        let settings = try XCTUnwrap(UserDefaults(suiteName: suite))
        LibraryBrowse(sort: .oldest).remember(in: settings)
        let runtime = try RustRuntime(root: FixtureCatalog.directory())
        let model = LibraryModel(runtime: runtime) { _ in throw CancellationError() }
        model.rememberBrowsing(in: settings)
        _ = try await model.beginEvent(
            ["type": .string("initialize"), "scope": .string("test")], runtime: runtime
        )
        let view = try await runtime.view()
        XCTAssertEqual(view.browser.sort, .oldest)
    }
}
