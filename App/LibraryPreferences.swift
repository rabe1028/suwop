import Foundation
import SuwopShell

/// The order and the screenshots are how people like their library. Conditions are for the moment.
extension LibraryBrowse {
    private static let sortSetting = "librarySort"
    private static let screenshotsSetting = "libraryHidesScreenshots"

    init(rememberedIn settings: UserDefaults) {
        self.init(
            hidesScreenshots: settings.bool(forKey: Self.screenshotsSetting),
            sort: settings.string(forKey: Self.sortSetting).flatMap(PhotoSort.init) ?? .newest
        )
    }

    func remember(in settings: UserDefaults) {
        settings.set(hidesScreenshots, forKey: Self.screenshotsSetting)
        settings.set(sort.rawValue, forKey: Self.sortSetting)
    }
}

extension LibraryModel {
    func rememberBrowsing(in settings: UserDefaults) {
        browseSettings = settings
        libraryBrowse = LibraryBrowse(rememberedIn: settings)
    }

    /// The first photos on screen already follow the remembered choices.
    func browseAsRemembered(_ runtime: RustRuntime) async throws {
        if browseSettings != nil {
            _ = try await runtime.browse(libraryBrowse.options)
        }
    }
}
