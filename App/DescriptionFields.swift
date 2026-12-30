import SuwopShell
import SwiftUI

struct DescriptionFields: View {
    let provider: Provider
    @Binding var drafts: DescriptionDrafts
    let read: () -> Void

    var body: some View {
        if provider == .apple, drafts.isListed {
            Picker("書く場所", selection: $drafts.place) {
                Text("Photosのキャプション").tag(DescriptionPlace.provider)
                Text("アプリ内だけの説明").tag(DescriptionPlace.app)
            }
            .accessibilityIdentifier("metadataDescriptionPlace")
        }
        if drafts.selected.current != nil {
            TextEditor(text: $drafts.selected.text)
                .frame(minHeight: 120)
                .accessibilityLabel(title)
                .accessibilityIdentifier("metadataDescription")
        }
        if let obstacle = drafts.obstacle {
            Label(obstacle, systemImage: "info.circle")
                .accessibilityIdentifier("metadataDescriptionIssue")
        }
        if drafts.selected.isOvertaken, let current = drafts.selected.current {
            VStack(alignment: .leading) {
                Text("編集中に説明が変わりました。保存すると、次の説明を置き換えます。").font(.caption)
                Text(current.isEmpty ? "（説明なし）" : current).textSelection(.enabled)
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("metadataDescriptionOvertaken")
        }
        if drafts.canRead {
            Button("保存先の説明を読み込む", action: read)
                .accessibilityIdentifier("readMetadataDescription")
        }
        if let text = drafts.captionSuggestion {
            Button("アプリ内の説明をここへ写す") { drafts.provider.text = text }
                .accessibilityIdentifier("copyDescriptionToCaption")
        }
        Text(scope).font(.caption).accessibilityIdentifier("metadataDescriptionScope")
    }

    private var title: String {
        provider == .apple && drafts.place == .provider ? "Photosのキャプション" : "説明"
    }

    private var scope: String {
        switch (provider, drafts.place) {
        case (.apple, .provider): "Apple Photosのキャプションを変更し、読み直して確認します。写真アプリなどにも表示されます。"
        case (.apple, .app): "このアプリ内の説明です。Apple Photosのキャプションには同期しません。"
        default: "Immichの説明を変更し、保存先から再取得して確認します。"
        }
    }
}
