import SuwopShell
import SwiftUI

struct KeywordChoices: View {
    @ObservedObject var model: LibraryModel
    let spec: BrowserOptions
    @Binding var conditions: [PhotoCondition]
    @State private var word = ""
    @State private var reads = SuggestionReads()

    private var typed: String {
        word.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var question: SuggestionQuestion {
        SuggestionQuestion(.init(axes: [.keyword], limit: 20, spec: spec, word: typed), reader: model.query)
    }

    /// The others stay in sight until they are counted again for the chosen keywords.
    private var offered: [SearchSuggestion] {
        (reads.answered?.suggestions ?? []).filter { !conditions.keywords.contains($0.text) }
    }

    private var isOffered: Bool {
        !typed.isEmpty || !conditions.keywords.isEmpty || !offered.isEmpty
    }

    var body: some View {
        Section {
            if isOffered {
                TextField("キーワードを検索", text: $word).accessibilityIdentifier("keywordSearch")
            }
            ForEach(conditions.keywords, id: \.self) { row($0, count: nil) }
            ForEach(offered, id: \.text) { row($0.text, count: $0.count) }
        } header: {
            if isOffered {
                Text("キーワード")
            }
        } footer: {
            if isOffered {
                Text("複数選ぶと、すべてのキーワードを含む写真だけを表示します。")
            }
        }
        .task(id: question) { await reads.follow(question, in: model) }
    }

    private func row(_ keyword: String, count: Int64?) -> some View {
        ChoiceRow(title: keyword, symbol: "tag", count: count, isOn: $conditions[contains: .keyword(keyword)])
    }
}
