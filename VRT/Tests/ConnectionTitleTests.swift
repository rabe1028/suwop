import SuwopShell
@testable import SuwopVRTHost
import XCTest

final class ConnectionTitleTests: XCTestCase {
    private func destination(
        _ provider: Provider, _ scope: String, host: String? = nil, label: String? = nil
    ) -> GalleryDestination {
        GalleryDestination(host: host, key: .init(provider: provider, scope: scope), label: label)
    }

    func testUniqueAccountsKeepTheirPlainTitles() {
        let titles = GalleryStorageChoice.named([
            destination(.apple, "apple"),
            destination(.immich, "a", host: "photos.example"),
            destination(.amazon, "z"),
        ]).map(\.title)
        XCTAssertEqual(titles, ["Apple Photos", "Immich（photos.example）", "Amazon Photos"])
    }

    func testOnlyDuplicateTitlesAreNumberedAndLabelsReplaceTheHost() {
        let titles = GalleryStorageChoice.named([
            destination(.immich, "a", host: "photos.example"),
            destination(.immich, "b", host: "photos.example"),
            destination(.immich, "c", host: "photos.example", label: "家族"),
            destination(.amazon, "x"),
            destination(.amazon, "y"),
        ]).map(\.title)
        XCTAssertEqual(titles, [
            "Immich（photos.example）（接続 1）",
            "Immich（photos.example）（接続 2）",
            "Immich（家族）",
            "Amazon Photos（接続 1）",
            "Amazon Photos（接続 2）",
        ])
    }
}
