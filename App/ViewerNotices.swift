import SuwopShell
import SwiftUI

struct ViewerNotices: View {
    let model: LibraryModel
    let photo: UnifiedPhoto
    let record: AssetReply?
    @State private var sceneID = UUID().uuidString

    var body: some View {
        if model.selectedPresentation(photo) != nil {
            Text("表示のみ — この表示元の共有・編集・再生・転送はできません。")
                .font(.caption).padding(.horizontal).accessibilityIdentifier("ordinarySelectedReadOnly")
        }
        if model.pairedPresentation(photo) != nil {
            Text("表示と Live Photo の再生のみ。共有・編集・転送はできません。")
                .font(.caption).padding(.horizontal).accessibilityIdentifier("ordinaryLivePairReadOnly")
        }
        if let gap = model.info(photo)?.rawGaps.first {
            RepairRawButton(model: model, gap: gap, sceneID: sceneID)
            #if os(macOS)
                .background(NativeScenePresentationAnchor(sceneID: sceneID))
            #endif
        }
        #if os(macOS)
            if let notice = record?.rawSavings, record?.asset?.key == model.displayedSource(photo)?.key {
                Text(verbatim: notice).font(.caption).textSelection(.enabled)
            }
        #endif
        if record?.pastIndex == true, record?.asset?.key == model.displayedSource(photo)?.key {
            Text("変更前に原本を照合済み（現在の原本は未確認）").font(.caption)
        }
        if record?.sharedIndex == true, record?.asset?.key == model.displayedSource(photo)?.key {
            Text("共有索引あり（この端末では未照合）").font(.caption)
        }
        #if os(macOS)
            if record?.appleHint == true, record?.asset?.key == model.displayedSource(photo)?.key {
                Text("Immichに指紋の一致候補あり（原本は未確認）").font(.caption)
            }
        #endif
    }
}
