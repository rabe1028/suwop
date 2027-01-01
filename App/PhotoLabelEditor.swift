import SuwopShell
import SwiftUI

struct PhotoLabelEditor: View {
    let target: MetadataTarget
    @ObservedObject var model: LibraryModel
    @Environment(\.dismiss) private var dismiss
    @State private var draft: KeywordDraft
    @State private var word = ""
    @State private var submitting = false
    @State private var failure: String?

    init(target: MetadataTarget, model: LibraryModel) {
        self.target = target
        self.model = model
        let labels = model.detail(containing: target)?.labels(of: target)
        _draft = State(initialValue: KeywordDraft(saved: labels?.keywords ?? []))
    }

    private var labels: PhotoLabels? {
        model.detail(containing: target)?.labels(of: target)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("変更する保存先") {
                    Text(target.provider.title)
                    if let reason = target.disabledReason {
                        Text(reason).foregroundStyle(.orange)
                    }
                }
                if let labels {
                    keywordSection(labels).disabled(!canEdit)
                }
                MetadataHistorySection(target: target, model: model, restored: { _ in followStorage() })
                if let failure {
                    Text(failure).foregroundStyle(.red)
                }
                if submitting || model.isBusy {
                    ProgressView(model.status)
                }
            }
            .scrollDismissesKeyboard(.immediately)
            .navigationTitle("キーワード").inlineTitle()
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("閉じる") { dismiss() }.disabled(submitting) }
                ToolbarItem(placement: .confirmationAction) {
                    Button("保存") { save() }
                        .disabled(!canEdit || draft.change == nil && word.allSatisfy(\.isWhitespace))
                        .accessibilityIdentifier("saveKeywords")
                }
            }
        }
        .onChange(of: labels) { _, next in
            if let next {
                draft.follow(next.keywords ?? [])
            } else {
                dismiss()
            }
        }
        #if os(macOS)
        .frame(minWidth: 460, minHeight: 480)
        #endif
    }

    private func keywordSection(_ labels: PhotoLabels) -> some View {
        Section {
            ForEach(draft.words, id: \.self) { word in
                HStack {
                    Text(word)
                    Spacer()
                    Button("「\(word)」を外す", systemImage: "minus.circle.fill", role: .destructive) {
                        draft.remove(word)
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .accessibilityIdentifier("removeKeyword")
                }
            }
            HStack {
                TextField("追加するキーワード", text: $word)
                    .onSubmit(add)
                    .accessibilityIdentifier("newKeyword")
                Button("追加", action: add)
                    .disabled(word.allSatisfy(\.isWhitespace))
                    .accessibilityIdentifier("addKeyword")
            }
        } header: { Text("キーワード") } footer: {
            Text(note(labels))
        }
    }

    private func note(_ labels: PhotoLabels) -> String {
        let scope = "追加・削除した語だけを保存先へ反映します。ほかのキーワードは変更しません。"
        return labels.keywordsVary ? "コピーごとに違うキーワードをまとめて表示しています。" + scope : scope
    }

    private var canEdit: Bool {
        !submitting && !model.isBusy && target.disabledReason == nil && labels?.keywords != nil
    }

    private func add() {
        draft.add(word)
        word = ""
    }

    private func followStorage() {
        draft.follow(labels?.keywords ?? [])
    }

    private func save() {
        add()
        guard let change = draft.change else { return }
        let words = draft.words
        failure = nil
        submitting = true
        model.editMetadata(target, edit: .keywords(change)) { success in
            submitting = false
            if success {
                draft.follow(words)
            } else {
                failure = model.errorMessage ?? "保存結果を確認してください。再送は行いません。"
            }
        }
    }
}
