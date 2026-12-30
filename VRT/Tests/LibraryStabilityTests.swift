import SuwopShell
@testable import SuwopVRTHost
import SwiftUI
import XCTest

@MainActor final class LibraryStabilityTests: XCTestCase {
    private final class Evaluations {
        var values: [Bool] = []

        func title(for value: Bool) -> String {
            values.append(value)
            return "\(value)"
        }
    }

    private struct Parent: View {
        @ObservedObject var model: LibraryModel

        var body: some View {
            GalleryView(model: model)
        }
    }

    private var windows: [UIWindow] = []

    override func tearDown() async throws {
        windows.forEach { $0.isHidden = true }
        windows = []
    }

    func testContentIsEvaluatedOnlyForTheFollowedValue() async throws {
        let library = try await DatedLibrary([0])
        let evaluations = Evaluations()
        try mount(LibraryFollower(model: library.model, value: \.showTrash) { shown in
            Text(verbatim: evaluations.title(for: shown))
        })
        try await eventually { !evaluations.values.isEmpty }
        let opened = evaluations.values.count
        for number in 0 ..< 5 {
            library.model.errorMessage = "\(number)"
            try await Task.sleep(for: .milliseconds(30))
        }
        XCTAssertEqual(evaluations.values.count, opened)
        library.model.showTrash = true
        try await eventually { evaluations.values.last == true }
    }

    func testPhotosInAnotherOrderTakeOverTheScrollView() async throws {
        let library = try await DatedLibrary(Array(0 ..< 60))
        let navigation = GalleryNavigation()
        let root = try mount(GalleryView(model: library.model, navigation: navigation))
        try await eventually { library.model.gallery?.visibleTile != nil }
        let scrollView = try XCTUnwrap(photoScrollView(in: root.view))
        let top = scrollView.contentOffset.y
        scrollView.setContentOffset(CGPoint(x: 0, y: 1200), animated: false)
        try await eventually { navigation.first != nil }
        let shown = library.model.gallery
        library.model.browse(BrowserOptions(filter: .all, query: "", sort: .oldest))
        try await eventually { library.model.gallery != shown && library.model.gallery?.visibleTile != nil }
        root.view.layoutIfNeeded()
        XCTAssertIdentical(photoScrollView(in: root.view), scrollView)
        try await eventually { scrollView.contentOffset.y == top }
        let first = try await library.tile(59)
        try await eventually { library.model.gallery?.visibleTile?.id == first.id }
        XCTAssertNil(navigation.first)
    }

    func testEveryVisibleDayIsReadInAnotherOrder() async throws {
        let library = try await DatedLibrary(Array(0 ..< 60))
        try mount(GalleryView(model: library.model))
        library.model.openGallery(.days)
        try await eventually { self.showsFirstDays(library.model.gallery) }
        let shown = library.model.gallery
        library.model.browse(BrowserOptions(filter: .all, query: "", sort: .oldest))
        try await eventually { library.model.gallery != shown && self.showsFirstDays(library.model.gallery) }
    }

    private func showsFirstDays(_ window: PhotoWindow?) -> Bool {
        guard let window, window.grouping == .days else { return false }
        return (0 ..< 3).allSatisfy { window.tile(row: 2 * $0 + 1, column: 0) != nil }
    }

    func testPhotosStayWhenTheirParentIsEvaluatedAgain() async throws {
        let library = try await DatedLibrary(Array(0 ..< 60))
        let root = try mount(Parent(model: library.model))
        try await eventually { self.photoScrollView(in: root.view) != nil }
        for _ in 0 ..< 5 {
            library.model.objectWillChange.send()
            try await Task.sleep(for: .milliseconds(30))
        }
        XCTAssertNotNil(photoScrollView(in: root.view))
    }

    func testEverySceneKeepsItsOwnColumnsAndPlace() async throws {
        let library = try await DatedLibrary(Array(0 ..< 300))
        try mount(GalleryView(model: library.model), width: 320)
        try await eventually { library.model.gallery?.visibleTile != nil }
        let columns = try XCTUnwrap(library.model.gallery?.width)
        let first = library.model.gallery?.visibleTile?.id

        let navigation = GalleryNavigation()
        let wide = try mount(GalleryView(model: library.model, navigation: navigation), width: 900)
        try await eventually {
            self.photoScrollView(in: wide.view)?.setContentOffset(CGPoint(x: 0, y: 4000), animated: false)
            return navigation.first != nil
        }
        XCTAssertEqual(library.model.gallery?.width, columns)
        XCTAssertEqual(library.model.gallery?.visibleTile?.id, first)

        let shown = library.model.gallery
        library.model.browse(BrowserOptions(filter: .all, query: "", sort: .oldest))
        try await eventually { library.model.gallery != shown && library.model.gallery?.visibleTile != nil }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(library.model.gallery?.width, columns)
    }

    func testAnotherSceneDrawsItsPhotosInItsOwnColumnsFromTheStart() async throws {
        let library = try await DatedLibrary(Array(0 ..< 300))
        try mount(GalleryView(model: library.model), width: 320)
        try await eventually { library.model.gallery?.visibleTile != nil }
        var drawn: [(window: PhotoWindow, columns: Int)] = []
        func photos(_ window: PhotoWindow) -> some View {
            if window.layout != nil {
                drawn.append((window, window.width))
            }
            return WindowedPhotoGrid(model: library.model, window: window, selecting: false, tap: { _ in })
        }
        try mount(SceneGallery(model: library.model, shared: library.model.gallery, content: photos), width: 900)
        try await eventually { drawn.last?.window.visibleTile != nil }
        try await Task.sleep(for: .milliseconds(100))
        XCTAssertNotEqual(drawn.first?.columns, PhotoWindow.columns)
        XCTAssertEqual(drawn.map(\.columns), drawn.map(\.window.width))
    }

    func testEverySceneOffersTheSameChoice() async throws {
        let library = try await DatedLibrary(Array(0 ..< 60))
        let scenes = try (0 ..< 2).map { _ in try mount(GalleryView(model: library.model)) }
        let months = Grouping.timeline.firstIndex(of: .months)
        library.model.show(LibraryBrowse(grouping: .months))
        try await eventually {
            scenes.allSatisfy { self.timelineChoice(in: $0.view)?.selectedSegmentIndex == months }
        }
        XCTAssertEqual(library.model.gallery?.grouping, .months)
        let later = try mount(GalleryView(model: library.model))
        try await eventually { self.timelineChoice(in: later.view)?.selectedSegmentIndex == months }
    }

    private func timelineChoice(in view: UIView) -> UISegmentedControl? {
        if let choice = view as? UISegmentedControl {
            return choice
        }
        for subview in view.subviews {
            if let choice = timelineChoice(in: subview) {
                return choice
            }
        }
        return nil
    }

    func testTimelineForgetsTheMonthsOfOtherPhotos() async throws {
        let library = try await DatedLibrary(Array(0 ..< 60))
        let months = TimelineMonths()
        try await months.load(opened(.newest, in: library))
        XCTAssertFalse(months.months.isEmpty)
        try await months.load(opened(.name, in: library))
        XCTAssertTrue(months.months.isEmpty)
    }

    private func opened(_ sort: PhotoSort, in library: DatedLibrary) async throws -> PhotoWindow {
        let window = try library.model.makeWindow(
            GalleryLayout(grouping: .all, spec: BrowserOptions(filter: .all, query: "", sort: sort)),
            reader: library.query
        )
        await window.open()
        return window
    }

    @discardableResult private func mount(_ view: some View, width: CGFloat? = nil) throws -> UIViewController {
        let scene = try XCTUnwrap(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        if let width {
            window.frame.size.width = width
        }
        let root = UIHostingController(rootView: view)
        window.rootViewController = root
        window.makeKeyAndVisible()
        root.view.layoutIfNeeded()
        windows.append(window)
        return root
    }

    private func photoScrollView(in view: UIView) -> UIScrollView? {
        if let scrollView = view as? UIScrollView, scrollView.contentSize.height > 1000 {
            return scrollView
        }
        for subview in view.subviews {
            if let scrollView = photoScrollView(in: subview) {
                return scrollView
            }
        }
        return nil
    }
}
