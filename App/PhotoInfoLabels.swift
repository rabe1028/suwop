import SuwopShell
import SwiftUI

struct PhotoLabelSections: View {
    let detail: SuwopShell.PhotoInfo
    @ObservedObject var model: LibraryModel
    let editKeywords: (MetadataTarget) -> Void

    var body: some View {
        if !model.isReadOnlyPresentation(detail.photo) {
            ForEach(detail.metadataTargets) { target in
                let labels = detail.labels(of: target)
                if labels.isKnown {
                    Section(title(target)) {
                        if labels.rating != nil || labels.ratingsVary {
                            PhotoRatingRow(labels: labels) { model.rate(target, stars: $0) }
                                .disabled(!canEdit(target))
                        }
                        if let keywords = labels.keywords {
                            Button { editKeywords(target) } label: { KeywordSummary(keywords: keywords) }
                                .disabled(!canEdit(target))
                                .accessibilityIdentifier("photoInfoKeywords")
                        }
                    }
                }
            }
        }
    }

    private func title(_ target: MetadataTarget) -> String {
        detail.metadataTargets.count > 1 ? "\(target.provider.title) の評価とキーワード" : "評価とキーワード"
    }

    private func canEdit(_ target: MetadataTarget) -> Bool {
        let photo = detail.photo
        return !model.isBusy && target.disabledReason == nil
            && model.canOperate(on: photo.assets.filter { target.keys.contains($0.key) }, of: photo)
    }
}

private struct KeywordSummary: View {
    let keywords: [String]

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text("キーワード")
                Text(keywords.isEmpty ? "なし" : keywords.joined(separator: "、"))
                    .font(.subheadline).foregroundStyle(.secondary)
            }
        } icon: {
            Image(systemName: "tag")
        }
    }
}

struct PhotoRatingRow: View {
    let labels: PhotoLabels
    let rate: (Int) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            ViewThatFits(in: .horizontal) {
                HStack {
                    Text("評価")
                    Spacer()
                    stars
                }
                VStack(alignment: .leading) {
                    Text("評価")
                    stars
                }
            }
            if labels.ratingsVary {
                Text("コピーごとに評価が違います。選ぶと、この保存先のすべてのコピーに反映します。")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
    }

    private var stars: some View {
        HStack(spacing: 8) {
            ForEach(1 ... 5, id: \.self) { star in
                let isLit = star <= labels.rating ?? 0
                Button { rate(star == labels.rating ? 0 : star) } label: {
                    Image(systemName: isLit ? "star.fill" : "star")
                        .foregroundStyle(isLit ? AnyShapeStyle(.yellow) : AnyShapeStyle(.tertiary))
                        .frame(minWidth: 28, minHeight: 28)
                        .contentShape(.rect)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("評価 \(star)")
                .accessibilityHint(star == labels.rating ? "評価を消します" : "")
                .accessibilityAddTraits(star == labels.rating ? .isSelected : [])
                .accessibilityIdentifier("photoRating-\(star)")
            }
        }
    }
}

extension LibraryModel {
    func rate(_ target: MetadataTarget, stars: Int) {
        editMetadata(target, edit: .rating(.init(stars: Int64(stars)))) { _ in }
    }
}
