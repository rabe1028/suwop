import SwiftUI

extension View {
    @MainActor func libraryErrorAlert(_ model: LibraryModel, active: Bool = true) -> some View {
        alert("操作を完了できませんでした", isPresented: Binding(
            get: { active && model.errorMessage != nil },
            set: {
                if active, !$0 {
                    model.errorMessage = nil
                }
            }
        )) {
            Button("閉じる", role: .cancel) { model.errorMessage = nil }
        } message: { Text(model.errorMessage ?? "") }
    }
}
