import SwiftUI

@MainActor enum MenuEntry {
    case action(String, symbol: String? = nil, id: String? = nil, isEnabled: Bool = true, @MainActor () -> Void)
    case choice(String, symbol: String? = nil, isEnabled: Bool = true, selected: Bool, @MainActor () -> Void)
    case note(String)
    indirect case menu(String, symbol: String, id: String? = nil, [MenuEntry])
    indirect case section([MenuEntry])

    static func choice<Value: Equatable>(
        _ title: String, symbol: String? = nil, _ value: Value, in selection: Binding<Value>
    ) -> Self {
        .choice(title, symbol: symbol, selected: selection.wrappedValue == value) { selection.wrappedValue = value }
    }

    static func toggle(_ title: String, isEnabled: Bool = true, _ isOn: Binding<Bool>) -> Self {
        .choice(title, isEnabled: isEnabled, selected: isOn.wrappedValue) { isOn.wrappedValue.toggle() }
    }
}

/// For toolbars, where the system builds every item of a `Menu` before it is opened.
/// On iOS the entries of this menu are asked for when it opens.
struct OnDemandMenu: View {
    let title: String
    let symbol: String
    let id: String
    /// A button that shares its bar with no other is round.
    var isAlone = false
    let entries: @MainActor () -> [MenuEntry]

    var body: some View {
        #if os(iOS)
            MenuButton(title: title, symbol: symbol, id: id, isAlone: isAlone, entries: entries)
        #else
            Menu { MenuEntries(entries: entries()) } label: { Label(title, systemImage: symbol) }
                .accessibilityIdentifier(id)
                // Preserve the toolbar hit area without resolving the automatic menu style on first display.
                .menuStyle(.button)
        #endif
    }
}

#if os(iOS)
    private struct MenuButton: UIViewRepresentable {
        let title: String
        let symbol: String
        let id: String
        let isAlone: Bool
        let entries: @MainActor () -> [MenuEntry]

        func makeUIView(context _: Context) -> UIButton {
            var configuration = UIButton.Configuration.plain()
            configuration.baseForegroundColor = .label
            configuration.contentInsets = .zero
            configuration.preferredSymbolConfigurationForImage = .init(textStyle: .body, scale: .large)
                .applying(UIImage.SymbolConfiguration(weight: .medium))
            let button = UIButton(configuration: configuration)
            button.maximumContentSizeCategory = .extraExtraLarge
            button.showsMenuAsPrimaryAction = true
            button.isPointerInteractionEnabled = true
            button.showsLargeContentViewer = true
            button.addInteraction(UILargeContentViewerInteraction())
            return button
        }

        func sizeThatFits(_: ProposedViewSize, uiView button: UIButton, context _: Context) -> CGSize? {
            CGSize(width: isAlone ? 36 : button.intrinsicContentSize.width + 14, height: 44)
        }

        func updateUIView(_ button: UIButton, context _: Context) {
            let image = UIImage(systemName: symbol)
            button.configuration?.image = image
            button.largeContentImage = image
            button.largeContentTitle = title
            button.accessibilityLabel = title
            button.accessibilityIdentifier = id
            let opened = UIDeferredMenuElement.uncached { [entries] show in show(entries().map(\.element)) }
            button.menu = UIMenu(children: [opened])
        }
    }

    private extension MenuEntry {
        var element: UIMenuElement {
            switch self {
            case let .action(title, symbol, id, isEnabled, perform):
                let action = Self.item(title, symbol: symbol, isEnabled: isEnabled, perform)
                action.accessibilityIdentifier = id
                return action
            case let .choice(title, symbol, isEnabled, selected, perform):
                let choice = Self.item(title, symbol: symbol, isEnabled: isEnabled, perform)
                choice.state = selected ? .on : .off
                return choice
            case let .note(title):
                return UIAction(title: title, attributes: .disabled) { _ in }
            case let .menu(title, symbol, id, entries):
                let menu = UIMenu(title: title, image: UIImage(systemName: symbol), children: entries.map(\.element))
                menu.accessibilityIdentifier = id
                return menu
            case let .section(entries):
                return UIMenu(options: .displayInline, children: entries.map(\.element))
            }
        }

        private static func item(
            _ title: String, symbol: String?, isEnabled: Bool, _ perform: @escaping @MainActor () -> Void
        ) -> UIAction {
            let image = symbol.flatMap { UIImage(systemName: $0) }
            return UIAction(title: title, image: image, attributes: isEnabled ? [] : .disabled) { _ in perform() }
        }
    }
#else
    private struct MenuEntries: View {
        let entries: [MenuEntry]

        var body: some View {
            ForEach(entries.indices, id: \.self) { item(entries[$0]) }
        }

        @ViewBuilder private func item(_ entry: MenuEntry) -> some View {
            switch entry {
            case let .action(title, symbol, _, isEnabled, perform):
                Button(action: perform) { label(title, symbol: symbol) }.disabled(!isEnabled)
            case let .choice(title, symbol, isEnabled, selected, perform):
                Toggle(isOn: Binding(get: { selected }, set: { _ in perform() })) { label(title, symbol: symbol) }
                    .disabled(!isEnabled)
            case let .note(title):
                Text(title)
            case let .menu(title, symbol, _, entries):
                Menu(title, systemImage: symbol) { MenuEntries(entries: entries) }
            case let .section(entries):
                Section { MenuEntries(entries: entries) }
            }
        }

        @ViewBuilder private func label(_ title: String, symbol: String?) -> some View {
            if let symbol {
                Label(title, systemImage: symbol)
            } else {
                Text(title)
            }
        }
    }
#endif
