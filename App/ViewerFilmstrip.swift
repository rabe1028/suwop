import SuwopShell
import SwiftUI

struct ViewerFilmstrip: View {
    private static let width: CGFloat = 32
    private static let height: CGFloat = 44
    private static let stride = width + 2
    @ObservedObject var model: LibraryModel
    let photos: ViewerPhotos
    @State private var position = ScrollPosition(edge: .leading)
    @State private var dragging = false
    @State private var center = 0

    var body: some View {
        if let index = photos.index, let total = photos.total, total > 1 {
            GeometryReader { geometry in
                ScrollView(.horizontal) {
                    strip(total: total, width: geometry.size.width)
                }
                .scrollIndicators(.hidden)
                .scrollPosition($position)
                .onScrollPhaseChange { _, phase in dragging = phase == .interacting || phase == .decelerating }
                .onScrollGeometryChange(for: Int.self) { scroll in
                    min(max(0, Int((scroll.contentOffset.x / Self.stride).rounded())), total - 1)
                } action: { _, next in
                    center = next
                    if dragging, next != photos.index {
                        photos.show(next)
                    }
                }
                .onChange(of: photos.index, initial: true) { previous, next in
                    if !dragging, let next {
                        follow(next, animated: previous != nil && previous != next)
                    }
                }
                .onAppear { follow(index, animated: false) }
            }
            .frame(height: Self.height)
            .sensoryFeedback(.selection, trigger: photos.index) { _, _ in dragging }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("写真の位置")
            .accessibilityValue("\(index + 1) / \(total)")
            .accessibilityAdjustableAction { direction in
                photos.turn(by: direction == .increment ? 1 : -1)
            }
            .accessibilityIdentifier("viewerFilmstrip")
        }
    }

    private func follow(_ index: Int, animated: Bool) {
        center = index
        withAnimation(animated ? .snappy : nil) {
            position.scrollTo(x: CGFloat(index) * Self.stride)
        }
    }

    /// Only the photos in sight are laid out, so a strip of a whole library stays cheap.
    private func strip(total: Int, width: CGFloat) -> some View {
        let reach = Int(width / Self.stride / 2) + 4
        let first = max(0, min(center, total - 1) - reach)
        let end = min(total, center + reach + 1)
        return HStack(spacing: 0) {
            Color.clear.frame(width: CGFloat(first) * Self.stride)
            ForEach(first ..< max(first, end), id: \.self) { index in
                thumbnail(index).padding(.trailing, Self.stride - Self.width)
            }
            Color.clear.frame(width: CGFloat(total - max(first, end)) * Self.stride)
        }
        .padding(.leading, (width - Self.width) / 2)
        .padding(.trailing, (width - Self.stride) / 2)
    }

    private func thumbnail(_ index: Int) -> some View {
        Button { photos.show(index) } label: {
            CoverImage(model: model, cover: photos.tile(at: index)?.preview)
                .frame(width: Self.width, height: Self.height)
                .clipShape(.rect(cornerRadius: 4))
                .overlay {
                    if index == photos.index {
                        RoundedRectangle(cornerRadius: 4).strokeBorder(.white, lineWidth: 2)
                    }
                }
        }.buttonStyle(.plain)
    }
}
