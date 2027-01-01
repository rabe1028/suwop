import SuwopShell
import SwiftUI

struct ScreenSection<Trailing: View, Content: View>: View {
    let title: String
    @ViewBuilder let trailing: () -> Trailing
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(title).font(.title3.bold()).accessibilityAddTraits(.isHeader)
                Spacer()
                trailing().font(.subheadline).modifier(SectionActions())
            }
            content()
        }
    }
}

/// The heading keeps its height while its actions are as large as a finger needs.
private struct SectionActions: ViewModifier {
    func body(content: Content) -> some View {
        #if os(iOS)
            content.buttonStyle(SectionActionStyle()).padding(.vertical, -12)
        #else
            content
        #endif
    }
}

#if os(iOS)
    private struct SectionActionStyle: ButtonStyle {
        func makeBody(configuration: Configuration) -> some View {
            configuration.label
                .foregroundStyle(.tint)
                .sectionActionArea()
                .opacity(configuration.isPressed ? 0.3 : 1)
        }
    }
#endif

extension View {
    func sectionActionArea() -> some View {
        #if os(iOS)
            frame(minWidth: 44, minHeight: 44, alignment: .trailing).contentShape(.rect)
        #else
            self
        #endif
    }
}

extension ScreenSection where Trailing == EmptyView {
    init(_ title: String, @ViewBuilder content: @escaping () -> Content) {
        self.init(title: title, trailing: { EmptyView() }, content: content)
    }
}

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

struct MediaKindLabel: View {
    let filter: PhotoFilter
    let count: Int64

    var body: some View {
        HStack {
            Label(filter.title, systemImage: filter.symbol)
            Spacer()
            Text(count.formatted()).foregroundStyle(.secondary)
        }
        .font(.subheadline)
        .padding(12)
        .panel(cornerRadius: 12)
        .accessibilityElement(children: .combine)
    }
}

struct PanelRow: View {
    let title: String
    let symbol: String

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol).foregroundStyle(.tint).frame(width: 28)
            Text(title).multilineTextAlignment(.leading)
            Spacer()
            Image(systemName: "chevron.right").font(.footnote.bold()).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 14).padding(.vertical, 12)
        .contentShape(.rect)
    }
}

extension View {
    func leadingTitle() -> some View {
        #if os(iOS)
            toolbarTitleDisplayMode(.inlineLarge)
        #else
            self
        #endif
    }

    func inlineTitle() -> some View {
        #if os(iOS)
            navigationBarTitleDisplayMode(.inline)
        #else
            self
        #endif
    }

    func panel(cornerRadius: CGFloat = 16) -> some View {
        background(.quaternary.opacity(0.6), in: .rect(cornerRadius: cornerRadius))
    }
}
