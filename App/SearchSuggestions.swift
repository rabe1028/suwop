import SuwopShell
import SwiftUI

struct SearchSuggestions: View {
    let model: LibraryModel
    let search: PhotoSearch
    let reads: SuggestionReads
    let openAnalysis: () -> Void

    private var candidates: [SearchCandidate] {
        search.candidates(from: reads, for: model)
    }

    private var hasNoSuggestion: Bool {
        guard let outline = search.answer?.outline else { return false }
        return search.recent.phrases.isEmpty && outline.kinds.isEmpty && outline.periods.isEmpty
            && candidates.isEmpty
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                if hasNoSuggestion {
                    ContentUnavailableView(
                        "写真を検索",
                        systemImage: "magnifyingglass",
                        description: Text("日付、種類、アルバム、名前、写っているものを、ひとつの欄で探せます。")
                    )
                }
                if !search.recent.phrases.isEmpty {
                    recent
                }
                if let choices = search.answer?.outline.choices(besides: []), !choices.isEmpty {
                    kinds(choices)
                }
                ForEach(SuggestionAxis.browsed, id: \.self) { axis in
                    offered(candidates.filter { $0.axis == axis }, on: axis)
                }
                if let periods = search.answer?.outline.periods, !periods.isEmpty {
                    years(periods)
                }
                if let semantic = model.semanticSearch {
                    ContentSearchPrompt(semantic: semantic, openAnalysis: openAnalysis)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding()
        }
    }

    private var recent: some View {
        ScreenSection(title: "最近の検索") {
            Button("消去") { search.forgetRecent() }.accessibilityLabel("最近の検索を消去")
        } content: {
            ForEach(search.recent.phrases, id: \.self) { phrase in
                Button { search.ask(phrase) } label: {
                    Label(phrase.title, systemImage: "clock.arrow.circlepath")
                        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
                        .contentShape(.rect)
                }.buttonStyle(.plain)
            }
        }
    }

    private func kinds(_ choices: [SearchKindChoice]) -> some View {
        ScreenSection("種類") {
            ReadableGrid(narrowest: 150, limit: 280, spacing: 8, rowSpacing: 8) {
                ForEach(choices) { tile(.condition($0.condition), count: $0.count) }
            }
        }
    }

    @ViewBuilder private func offered(_ candidates: [SearchCandidate], on axis: SuggestionAxis) -> some View {
        if !candidates.isEmpty {
            ScreenSection(axis.title) {
                ReadableGrid(narrowest: 150, limit: 280, spacing: 8, rowSpacing: 8) {
                    ForEach(candidates) { tile($0.token, count: $0.count) }
                }
            }
        }
    }

    private func tile(_ token: SearchToken, count: Int64) -> some View {
        Button { search.narrow(by: token) } label: {
            HStack {
                Label(token.title, systemImage: token.symbol)
                Spacer()
                Text(count.formatted()).foregroundStyle(.secondary)
            }
            .font(.subheadline)
            .padding(12)
            .panel(cornerRadius: 12)
            .accessibilityElement(children: .combine)
        }.buttonStyle(.plain)
    }

    private func years(_ periods: [SearchPeriod]) -> some View {
        ScreenSection("時期") {
            ReadableGrid(narrowest: 104, spacing: 12, rowSpacing: 16) {
                ForEach(periods, id: \.phrase) { period in
                    Button { search.typed = period.phrase } label: {
                        CoverCard(
                            model: model,
                            cover: period.cover,
                            title: period.phrase,
                            detail: "\(period.count.formatted()) 枚"
                        )
                    }.buttonStyle(.plain)
                }
            }
        }
    }
}

struct ContentSearchPrompt: View {
    @ObservedObject var semantic: SemanticSearchModel
    let openAnalysis: () -> Void

    private var analyzed: Int64 {
        semantic.status?.indexed ?? 0
    }

    private var remaining: Int64 {
        semantic.status?.awaitingEmbeddings ?? 0
    }

    private var finished: Bool {
        semantic.status?.activeGeneration != nil && remaining == 0
    }

    var body: some View {
        if semantic.unavailable == nil, !finished {
            VStack(alignment: .leading, spacing: 10) {
                Label("写真に写っているものでも検索", systemImage: "sparkle.magnifyingglass").font(.headline)
                if semantic.inference == nil {
                    Text("「海辺で遊ぶ犬」のような文章で探せます。解析はこの端末だけで行い、写真を外部へ送りません。")
                        .font(.subheadline).foregroundStyle(.secondary)
                } else {
                    ProgressView(value: Double(analyzed), total: Double(max(1, analyzed + remaining)))
                    Text("\(analyzed.formatted()) 枚を解析済み・残り \(remaining.formatted()) 枚")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                HStack {
                    if !semantic.analyzing {
                        Button(semantic.inference == nil ? "解析を開始" : "解析を再開") { semantic.start() }
                            .buttonStyle(.borderedProminent).disabled(semantic.busy)
                    }
                    Button("解析の設定", action: openAnalysis).buttonStyle(.bordered)
                }.font(.subheadline)
            }
            .padding()
            .frame(maxWidth: .infinity, alignment: .leading)
            .panel()
            .accessibilityElement(children: .contain)
        }
    }
}
