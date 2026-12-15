#if os(macOS)
    import SuwopShell
    import SwiftUI

    @main @MainActor struct MacWindowHost: App {
        @State private var window: PhotoWindow?
        @State private var errorText: String?
        @State private var reader: LibraryQuery?
        private let registry = WindowRegistry()

        var body: some Scene {
            WindowGroup {
                Group {
                    if let window {
                        PerformancePhotoGrid(
                            window: window,
                            thumbnail: { _ in Image(systemName: "photo.fill") },
                            favorite: {
                                guard let reader, let tile = window.visibleTile else { return }
                                Task {
                                    do {
                                        let seq = try await reader.fixtureCommand(248, input: String(tile.id))
                                        registry.changed(seq)
                                    } catch { errorText = error.userFacingMessage }
                                }
                            },
                            displayed: { _, _ in }
                        )
                    } else if let errorText {
                        Text(errorText)
                    } else {
                        ProgressView()
                    }
                }.frame(minWidth: 520, minHeight: 640).task {
                    guard window == nil else { return }
                    do {
                        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
                        let query = try await LibraryQuery.seeded(directory, count: 100_000)
                        let grid = PhotoWindow(query: query, request: GalleryLayout(
                            grouping: .years, spec: BrowserOptions(filter: .all, query: "", sort: .newest)
                        ))
                        reader = query
                        registry.register(grid)
                        await grid.reload()
                        window = grid
                    } catch { errorText = error.userFacingMessage }
                }
            }
        }
    }
#endif
