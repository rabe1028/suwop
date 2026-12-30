import SuwopShell
import SwiftUI

struct SearchSuggestions: View {
    let model: LibraryModel
    let search: PhotoSearch
    let openAnalysis: () -> Void

    private var hasNoSuggestion: Bool {
        guard let outline = search.answer?.outline else { return false }
        return search.recent.texts.isEmpty && outline.kinds.isEmpty && outline.periods.isEmpty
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
                if !search.recent.texts.isEmpty {
                    recent
                }
                if let kinds = search.answer?.outline.kinds, !kinds.isEmpty {
                    mediaKinds(kinds)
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
            ForEach(search.recent.texts, id: \.self) { text in
                Button { search.typed = text } label: {
                    Label(text, systemImage: "clock.arrow.circlepath")
                        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
                        .contentShape(.rect)
                }.buttonStyle(.plain)
            }
        }
    }

    private func mediaKinds(_ kinds: [SearchKind]) -> some View {
        ScreenSection("種類") {
            ReadableGrid(narrowest: 150, limit: 280, spacing: 8, rowSpacing: 8) {
                ForEach(kinds, id: \.filter) { kind in
                    Button { search.typed = kind.filter.title } label: {
                        MediaKindLabel(filter: kind.filter, count: kind.count)
                    }.buttonStyle(.plain)
                }
            }
        }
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
