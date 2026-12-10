import Foundation
import SuwopShell

extension LibraryModel {
    func play(_ photo: UnifiedPhoto) {
        if let pair = pairedPresentation(photo) {
            immichLocked.ordinaryLivePair(type: "playOrdinaryLivePair", parent: pair.parentKey)
            return
        }
        do {
            try send([
                "type": .string("play"),
                "keys": .from(photo.assets.map(\.key)),
                "id": .string(UUID().uuidString),
            ])
        } catch { errorMessage = error.userFacingMessage }
    }

    var snapshots: [LibrarySnapshot] {
        view?.state.snapshots ?? []
    }

    func redactErrorAfterAccessChange() {
        if errorMessage != nil {
            errorMessage = "写真へのアクセスが変わりました。処理結果を確認してください。"
        }
    }

    var receipts: [TransferReceipt] {
        view?.state.receipts ?? []
    }

    var photos: [UnifiedPhoto] {
        view?.photos ?? []
    }

    var visiblePhotos: [UnifiedPhoto] {
        presentationIndex?.visiblePhotos ?? []
    }

    var galleryPhotoCount: String? {
        if view?.appleScanPreview == true {
            return "取得済みの写真・ビデオ \(visiblePhotos.count) 枚"
        }
        if isBusy, photos.isEmpty {
            return nil
        }
        return "\(visiblePhotos.count) 枚の写真・ビデオ"
    }

    var visibleRows: [LibraryPresentationIndex.Row] {
        presentationIndex?.visibleRows ?? []
    }

    var photoIDs: [String] {
        presentationIndex?.photoIDs ?? []
    }

    #if SUWOP_VRT
        var publishedAssetKeys: Set<AssetKey> {
            Set(photos.flatMap { $0.assets.map(\.key) })
        }
    #endif

    func playbackKind(_ photo: UnifiedPhoto) -> PlaybackKind? {
        pairedPresentation(photo) != nil ? .live : view?.media[photo.id]
    }

    func metadataTargets(_ photo: UnifiedPhoto) -> [MetadataTarget] {
        view?.metadataTargets[photo.id] ?? []
    }

    func editingTargets(_ photo: UnifiedPhoto) -> [EditingTarget] {
        view?.editingTargets[photo.id] ?? []
    }
}
