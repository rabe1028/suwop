import SwiftUI

struct ReadableGrid<Content: View>: View {
    private let limit: CGFloat
    private let spacing: CGFloat
    private let rowSpacing: CGFloat
    private let content: () -> Content
    @ScaledMetric private var narrowest: CGFloat

    init(
        narrowest: CGFloat,
        limit: CGFloat = 160,
        spacing: CGFloat,
        rowSpacing: CGFloat,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.limit = limit
        _narrowest = ScaledMetric(wrappedValue: narrowest, relativeTo: .subheadline)
        self.spacing = spacing
        self.rowSpacing = rowSpacing
        self.content = content
    }

    var body: some View {
        LazyVGrid(
            columns: [GridItem(.adaptive(minimum: min(narrowest, limit)), spacing: spacing, alignment: .top)],
            alignment: .leading,
            spacing: rowSpacing,
            content: content
        )
    }
}

extension View {
    func inlineTitle() -> some View {
        #if os(iOS)
            navigationBarTitleDisplayMode(.inline)
        #else
            self
        #endif
    }
}
