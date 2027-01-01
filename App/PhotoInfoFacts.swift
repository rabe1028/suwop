import SuwopShell
import SwiftUI

struct PhotoFacts: View {
    let detail: SuwopShell.PhotoInfo
    let shown: StoredAsset?
    @ObservedObject var model: LibraryModel
    let edit: (MetadataTarget) -> Void

    private var photo: UnifiedPhoto {
        detail.photo
    }

    var body: some View {
        Section {
            if let shown {
                Text(shown.capturedAt?.formatted(date: .complete, time: .shortened) ?? "撮影日時不明")
                    .font(.headline)
                if let description {
                    Text(description)
                        .textSelection(.enabled)
                        .accessibilityLabel("説明")
                        .accessibilityValue(description)
                        .accessibilityIdentifier("photoInfoDescription")
                }
                PhotoFileSummary(asset: shown)
            }
            ForEach(detail.metadataTargets) { target in
                Button { edit(target) } label: {
                    Label(title(target), systemImage: "calendar.badge.clock")
                }
                .disabled(model.isBusy || !model.canOperate(
                    on: photo.assets.filter { $0.key.provider == target.provider }, of: photo
                ))
            }
        } footer: {
            Text(facts.joined(separator: "・"))
        }
    }

    private var description: String? {
        guard !model.isReadOnlyPresentation(photo) else { return nil }
        let text = detail.shownDescription
        return text.isEmpty ? nil : text
    }

    private func title(_ target: MetadataTarget) -> String {
        detail.metadataTargets.count > 1 ? "\(target.provider.title) の日時・位置情報を変更" : "日時・位置情報を変更"
    }

    private var facts: [String] {
        [photo.presence.title, photo.rawFormatTitle, photo.hasImmichStack ? "Immich スタック（閲覧可能な原本のみ）" : nil]
            .compactMap(\.self)
    }
}

extension LibraryModel {
    func shownAsset(of photo: UnifiedPhoto) -> StoredAsset? {
        let key = displayedSource(photo)?.key
        return photo.assets.first { $0.key == key } ?? photo.assets.first
    }

    func isOrdinary(_ asset: StoredAsset, in detail: SuwopShell.PhotoInfo) -> Bool {
        !isReadOnly(asset.key) && detail.operationKeys.contains(asset.key)
    }
}
