import SwiftUI

/// The screens of one window that tell what went wrong, the frontmost last.
/// An alert from behind a sheet would close that sheet without being seen itself.
@MainActor @Observable final class FailureScreens {
    private var screens: [UUID] = []

    func isInFront(_ screen: UUID) -> Bool {
        screens.last == screen
    }

    func open(_ screen: UUID) {
        close(screen)
        screens.append(screen)
    }

    func close(_ screen: UUID) {
        screens.removeAll { $0 == screen }
    }
}

extension EnvironmentValues {
    @Entry var failureScreens: FailureScreens?
}

extension View {
    @MainActor func libraryErrorAlert(_ model: LibraryModel) -> some View {
        modifier(FailureReport(model: model, inAlert: true))
    }

    /// For a screen that shows the error among its own contents.
    @MainActor func showsLibraryErrors(of model: LibraryModel) -> some View {
        modifier(FailureReport(model: model, inAlert: false))
    }
}

private struct FailureReport: ViewModifier {
    @ObservedObject var model: LibraryModel
    let inAlert: Bool
    @Environment(\.failureScreens) private var windowScreens
    @State private var ownScreens = FailureScreens()
    @State private var screen = UUID()

    private var screens: FailureScreens {
        windowScreens ?? ownScreens
    }

    private var showsAlert: Bool {
        inAlert && screens.isInFront(screen) && model.errorMessage != nil
    }

    func body(content: Content) -> some View {
        content
            .environment(\.failureScreens, screens)
            .alert("操作を完了できませんでした", isPresented: Binding(get: { showsAlert }, set: { _ in })) {
                // Not where the alert goes away: a closing sheet takes its alert along unread.
                Button("閉じる", role: .cancel) { model.errorMessage = nil }
            } message: { Text(model.errorMessage ?? "") }
            .onAppear { screens.open(screen) }
            .onDisappear {
                screens.close(screen)
                if !inAlert {
                    model.errorMessage = nil
                }
            }
    }
}
