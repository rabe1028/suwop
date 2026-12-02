import SwiftUI

extension View {
    @MainActor func libraryErrorAlert(_ model: LibraryModel) -> some View {
        alert("操作を完了できませんでした", isPresented: Binding(
            get: { model.errorMessage != nil },
            set: {
                if !$0 {
                    model.errorMessage = nil
                }
            }
        )) {
            Button("閉じる", role: .cancel) { model.errorMessage = nil }
        } message: { Text(model.errorMessage ?? "") }
    }
}
