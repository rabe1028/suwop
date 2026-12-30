import SwiftUI

extension View {
    /// Map tiles and place names come from a server, so they are not the same in every run.
    @MainActor func fixedPlaces() -> some View {
        environment(\.photoPlaceNames, PhotoPlaceNames { _ in "東京都千代田区" })
            .environment(\.showsMapTiles, false)
    }
}
