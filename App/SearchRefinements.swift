import SuwopShell
import SwiftUI

struct SearchChip: View {
    let title: String
    let count: Int64
    let symbol: String
    var opens = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Label {
                    Text("\(Text(verbatim: title))  \(Text(count.formatted()).foregroundStyle(.secondary))")
                } icon: { Image(systemName: symbol) }
                if opens {
                    Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(.secondary)
                        .accessibilityHidden(true)
                }
            }
        }
        .buttonStyle(.bordered).buttonBorderShape(.capsule).font(.subheadline).tint(.primary)
    }
}

extension SearchField {
    var title: String {
        switch self {
        case .name: "ファイル名"
        case .description: "説明"
        case .keyword: "キーワード"
        case .person: "人物"
        case .place: "場所"
        case .recognizedText: "写真の中の文字"
        case .scene: "場面"
        case .camera: "カメラ"
        }
    }
}

struct SearchKindChoice: Identifiable {
    let condition: PhotoCondition
    let count: Int64

    var id: PhotoCondition {
        condition
    }
}

extension SearchOutlineReply {
    /// The kinds are known by format once they are counted. Until then the files tell the basic ones.
    func choices(besides tokens: [SearchToken]) -> [SearchKindChoice] {
        let filters = kinds.compactMap { kind in
            PhotoCondition(kind.filter).map { SearchKindChoice(condition: $0, count: kind.count) }
        }
        let counted = media.map { media in
            filters.filter { $0.condition == .favorite }
                + media.map { SearchKindChoice(condition: .kind($0.kind), count: $0.count) }
        }
        return (counted ?? filters).filter { !tokens.contains(.condition($0.condition)) }
    }
}

private extension PhotoCondition {
    init?(_ filter: PhotoFilter) {
        switch filter {
        case .all: return nil
        case .favorites: self = .favorite
        case .photos: self = .kind(.photos)
        case .videos: self = .kind(.videos)
        case .live: self = .kind(.live)
        case .raw: self = .kind(.raw)
        }
    }
}
