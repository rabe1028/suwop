import SuwopShell
import SwiftUI

struct AlbumCreationView: View {
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var provider: Provider = .apple

    var body: some View {
        NavigationStack {
            Form {
                TextField("アルバム名", text: $title).accessibilityIdentifier("albumTitle")
                Picker("保存先", selection: $provider) {
                    ForEach(Provider.allCases.filter { $0 != .amazon }, id: \.self) { Text($0.title).tag($0) }
                }
            }
            .formStyle(.grouped)
            .navigationTitle("新規アルバム").inlineTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("キャンセル") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("作成") {
                        model.createAlbum(provider: provider, title: title)
                        dismiss()
                    }.disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || model.isBusy)
                }
            }
        }
        .libraryErrorAlert(model)
        .presentationDetents([.medium])
    }
}
