import SuwopShell
import SwiftUI

struct ViewerNotices: View {
    let model: LibraryModel
    let photo: UnifiedPhoto
    let record: AssetReply?
    @State private var sceneID = UUID().uuidString

    var body: some View {
        if model.selectedPresentation(photo) != nil {
            notice("表示のみ — この表示元の共有・編集・再生・転送はできません。")
                .accessibilityIdentifier("ordinarySelectedReadOnly")
        }
        if model.pairedPresentation(photo) != nil {
            notice("表示と Live Photo の再生のみ。共有・編集・転送はできません。")
                .accessibilityIdentifier("ordinaryLivePairReadOnly")
        }
        if let gap = model.info(photo)?.rawGaps.first {
            RepairRawButton(model: model, gap: gap, sceneID: sceneID)
                .font(.caption).buttonStyle(.glass)
            #if os(macOS)
                .background(NativeScenePresentationAnchor(sceneID: sceneID))
            #endif
        }
        if record?.pastIndex == true, record?.asset?.key == model.displayedSource(photo)?.key {
            notice("変更前に原本を照合済み（現在の原本は未確認）")
        }
        if record?.sharedIndex == true, record?.asset?.key == model.displayedSource(photo)?.key {
            notice("共有索引あり（この端末では未照合）")
        }
        #if os(macOS)
            if record?.appleHint == true, record?.asset?.key == model.displayedSource(photo)?.key {
                notice("Immichに指紋の一致候補あり（原本は未確認）")
            }
        #endif
    }

    private func notice(_ text: String) -> some View {
        Text(text).font(.caption).multilineTextAlignment(.center)
            .padding(.horizontal, 12).padding(.vertical, 6)
            .glassEffect(in: .rect(cornerRadius: 16))
            .padding(.horizontal)
    }
}
