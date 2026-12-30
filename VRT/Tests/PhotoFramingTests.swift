import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PhotoFramingTests: XCTestCase {
    override func setUp() async throws {
        UserDefaults.standard.removeObject(forKey: PhotoFraming.setting)
    }

    override func tearDown() async throws {
        UserDefaults.standard.removeObject(forKey: PhotoFraming.setting)
    }

    func testPhotosFillTheirSquaresUntilAnotherFramingIsChosen() {
        XCTAssertEqual(PhotoFraming.current, .square)
        UserDefaults.standard.set(PhotoFraming.whole.rawValue, forKey: PhotoFraming.setting)
        XCTAssertEqual(PhotoFraming.current, .whole)
        UserDefaults.standard.set("unknown", forKey: PhotoFraming.setting)
        XCTAssertEqual(PhotoFraming.current, .square)
    }

    func testACroppedPhotoNeverStandsInForTheWholeOne() async throws {
        let library = try await DatedLibrary([1])
        let model = library.model
        let asked = record(model)
        let photo = try await library.tile(1).preview

        for _ in 0 ..< 2 {
            let square = try await model.thumbnail(photo, framing: .square)
            let whole = try await model.thumbnail(photo, framing: .whole)
            XCTAssertEqual(square.size, Self.size(.square))
            XCTAssertEqual(whole.size, Self.size(.whole))
        }
        XCTAssertEqual(asked.framings, [.square, .whole])
    }

    func testPhotosAheadAreReadWithTheChosenFraming() async throws {
        let library = try await DatedLibrary([1])
        let model = library.model
        let asked = record(model)
        let photo = try await library.tile(1).preview
        UserDefaults.standard.set(PhotoFraming.whole.rawValue, forKey: PhotoFraming.setting)

        model.precache([photo], start: true)
        let id = model.tileID(photo, framing: .whole) as NSString
        try await eventually { model.thumbnails.object(forKey: id) != nil }
        XCTAssertEqual(asked.framings, [.whole])
        XCTAssertNil(model.thumbnails.object(forKey: model.tileID(photo, framing: .square) as NSString))
    }

    func testOnlyApplePhotosKeepsTwoThumbnails() async throws {
        let library = try await DatedLibrary([1])
        let model = library.model
        let apple = try await library.tile(1).preview
        var immich = apple
        immich.key.provider = .immich
        XCTAssertNotEqual(model.tileID(apple, framing: .square), model.tileID(apple, framing: .whole))
        XCTAssertEqual(model.tileID(immich, framing: .square), model.tileID(immich, framing: .whole))
    }

    private final class Asked {
        var framings: [PhotoFraming] = []
    }

    private func record(_ model: LibraryModel) -> Asked {
        let asked = Asked()
        model.fetchThumbnail = { _, _, _, framing in
            asked.framings.append(framing)
            return Self.image(framing)
        }
        return asked
    }

    private static func size(_ framing: PhotoFraming) -> CGSize {
        framing == .square ? CGSize(width: 30, height: 30) : CGSize(width: 40, height: 30)
    }

    private static func image(_ framing: PhotoFraming) -> PlatformImage {
        let size = size(framing)
        #if os(iOS)
            return UIGraphicsImageRenderer(size: size).image { _ in }
        #else
            return NSImage(size: size, flipped: false) { _ in true }
        #endif
    }
}
