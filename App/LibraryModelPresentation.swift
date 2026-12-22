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

    func redactErrorAfterAccessChange() {
        if errorMessage != nil {
            errorMessage = "写真へのアクセスが変わりました。処理結果を確認してください。"
        }
    }

    var browser: LibraryCounts? {
        gallery?.layout?.counts
    }

    var galleryPhotoCount: String? {
        guard let total = gallery?.layout?.total else { return nil }
        if isBusy, total == 0 {
            // The initial layout can complete before the independent access summary.
            guard let libraryInfo, libraryInfo.appleAccess != .unavailable,
                  gallery?.layout?.seq == catalogSeq else { return nil }
        }
        return view?.appleScanActive == true ? "取得済みの写真・ビデオ \(total) 枚" : "\(total) 枚の写真・ビデオ"
    }

    func info(_ photo: UnifiedPhoto) -> SuwopShell.PhotoInfo? {
        guard let detail, detail.members.map(\.key) == photo.assets.map(\.key) else { return nil }
        return detail
    }

    func playbackKind(_ photo: UnifiedPhoto) -> PlaybackKind? {
        pairedPresentation(photo) != nil ? .live : info(photo)?.media
    }

    func metadataTargets(_ photo: UnifiedPhoto) -> [MetadataTarget] {
        info(photo)?.metadataTargets ?? []
    }

    func editingTargets(_ photo: UnifiedPhoto) -> [EditingTarget] {
        info(photo)?.editingTargets ?? []
    }
}
