#if SUWOP_GALLERY_PERFORMANCE
    import SuwopShell
    import SwiftUI

    struct PerformancePhotoGrid: View {
        let window: PhotoWindow
        let thumbnail: (PreviewRef) -> Image?
        let favorite: () -> Void
        let displayed: (Int64, Bool) -> Void
        @State private var current = 0
        @State private var visible: [Int] = []
        private let height: CGFloat = 92

        var body: some View {
            ScrollViewReader { reader in
                VStack {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(0 ..< window.rowCount, id: \.self) { row in
                                line(row).frame(height: height).id(row)
                            }
                        }.scrollTargetLayout()
                    }
                    .onScrollGeometryChange(for: Int.self) { geometry in
                        max(0, Int(geometry.visibleRect.minY / height))
                    } action: { _, row in
                        current = row
                        window.approach(row)
                    }
                    .onScrollTargetVisibilityChange(idType: Int.self, threshold: 0.01) { rows in
                        visible = rows
                        window.show(rows)
                    }
                    .onChange(of: window.visibleTile?.id, initial: true) { _, _ in observe() }
                    .onChange(of: lastVisible) { _, _ in observe() }
                    HStack {
                        Button("先頭") { reader.scrollTo(0, anchor: .top) }
                        Menu(window.band(at: current).map(heading) ?? "年") {
                            ForEach(window.bands) { band in
                                Button(heading(band)) { reader.scrollTo(band.id, anchor: .top) }
                            }
                        }
                        Slider(value: Binding(
                            get: { Double(min(current, max(1, window.rowCount - 1))) },
                            set: { reader.scrollTo(Int($0), anchor: .top) }
                        ), in: 0 ... Double(max(1, window.rowCount - 1)))
                        Button(action: favorite) { Image(systemName: "heart") }.accessibilityLabel("お気に入りを切り替える")
                    }.padding(.horizontal)
                    if let failure = window.failure {
                        Text(failure)
                    }
                }
            }
        }

        private var lastVisible: Bool {
            let row = window.rowCount - 1
            return visible.contains(row) && window.tile(row: row, column: 0) != nil
        }

        private func observe() {
            if let tile = window.visibleTile {
                displayed(tile.id, lastVisible)
            }
        }

        private func heading(_ band: PhotoWindow.Band) -> String {
            guard let instant = band.section.start.instant else { return "撮影日不明" }
            return Date(timeIntervalSince1970: instant).formatted(.dateTime.year())
        }

        @ViewBuilder private func line(_ row: Int) -> some View {
            if let band = window.band(at: row), band.id == row {
                Text(heading(band)).font(.title2.bold()).frame(maxWidth: .infinity, alignment: .leading).padding()
            } else {
                HStack(spacing: 2) {
                    ForEach(0 ..< PhotoWindow.columns, id: \.self) { column in
                        Rectangle().fill(.secondary.opacity(0.16)).overlay {
                            if let tile = window.tile(row: row, column: column) {
                                thumbnail(tile.preview)?.resizable().scaledToFill()
                                if tile.badges & 1 != 0 {
                                    Image(systemName: "heart.fill").foregroundStyle(.white)
                                }
                            }
                        }.clipped()
                    }
                }.padding(.vertical, 1)
            }
        }
    }
#endif
