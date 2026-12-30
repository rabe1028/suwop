import SuwopShell
import SwiftUI

struct BurstBadge: View {
    let count: Int
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            Label("バースト \(count.formatted())枚", systemImage: "square.stack.3d.down.right").viewerBadge()
        }
        .buttonStyle(.plain)
        .accessibilityHint("バーストの写真を一覧します")
        .accessibilityIdentifier("showBurst")
    }
}

/// Leaves together with the burst, such as when its other photos were deleted.
struct BurstView: View {
    @ObservedObject var model: LibraryModel
    let photo: Int64
    let show: (PhotoTile) -> Void
    @State private var burst: Burst?
    @Environment(\.dismiss) private var dismiss

    private struct Moment: Equatable {
        let catalog: Int64
        let access: UUID
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 8)], spacing: 8) {
                    ForEach(burst?.photos ?? [], id: \.id) { cell($0) }
                }
                .padding()
            }
            .navigationTitle(burst.map { "バースト \($0.photos.count.formatted())枚" } ?? "バースト")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() } }
            }
        }
        .task(id: Moment(catalog: model.catalogSeq, access: model.thumbnailGeneration)) { await read() }
        #if os(macOS)
            .frame(minWidth: 480, minHeight: 360)
        #endif
    }

    private func read() async {
        do {
            let found = try await model.burst(of: photo)
            try Task.checkCancellation()
            burst = found
            if found == nil {
                dismiss()
            }
        } catch {
            if !Task.isCancelled {
                burst = nil
                model.errorMessage = error.userFacingMessage
            }
        }
    }

    private func cell(_ tile: PhotoTile) -> some View {
        let represents = tile.id == burst?.representative
        return Button { show(tile) } label: {
            CoverImage(model: model, cover: tile.preview)
                .aspectRatio(1, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 8))
                .overlay(alignment: .bottomLeading) {
                    if represents {
                        Text("代表").font(.caption.bold())
                            .padding(.horizontal, 8).padding(.vertical, 4)
                            .background(.thinMaterial, in: .capsule)
                            .padding(6)
                    }
                }
                .overlay {
                    if tile.id == photo {
                        RoundedRectangle(cornerRadius: 8).strokeBorder(.tint, lineWidth: 3)
                    }
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(represents ? "バーストの代表の写真" : "バーストの写真")
        .accessibilityValue(tile.id == photo ? "表示中" : "")
        .accessibilityIdentifier("burstPhoto-\(tile.id)")
    }
}
