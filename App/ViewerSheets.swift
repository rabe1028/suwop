import SuwopShell
import SwiftUI

enum ViewerSheet: Identifiable {
    case information(UnifiedPhoto)
    case hiddenPhotos
    case burst(Int64)
    case protect(AssetKey)
    case lock(AssetKey, paired: Bool)
    case copyEdits(UnifiedPhoto)
    case edit(UnifiedPhoto, reverting: Bool)

    var id: String {
        switch self {
        case .information: "information"
        case .hiddenPhotos: "hiddenPhotos"
        case let .burst(photo): "burst|\(photo)"
        case let .protect(key): "protect|\(key.id)"
        case let .lock(key, paired): "lock|\(paired)|\(key.id)"
        case .copyEdits: "copyEdits"
        case let .edit(_, reverting): "edit|\(reverting)"
        }
    }
}

/// Follows the photo while it reloads, and starts chosen work only after the sheet is gone.
/// A sheet about a photo leaves together with it.
struct ViewerSheetContent: View {
    @ObservedObject var model: LibraryModel
    let sheet: ViewerSheet
    let photo: UnifiedPhoto?
    let photos: ViewerPhotos
    let sceneID: String
    let afterwards: (@escaping @MainActor () -> Void) -> Void
    @State private var showsTransfers = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        switch sheet {
        case let .information(opened):
            if showsTransfers {
                TransfersView(model: model)
            } else {
                PhotoInfo(photo: opened, model: model, isLeaving: isGone(opened)) { showsTransfers = true }
                    .onChange(of: isGone(opened)) { dismiss() }
            }
        case .hiddenPhotos:
            AppleVisibilityView(model: model)
        case let .burst(photo):
            BurstView(model: model, photo: photo) { chosen in
                afterwards { photos.visit(chosen) }
                dismiss()
            }
            .libraryErrorAlert(model)
        case let .protect(key):
            ProtectedPhotosView(session: model.protection, sceneID: sceneID, protectingKeys: [key])
                .libraryErrorAlert(model)
        case let .lock(key, paired):
            ImmichLockedPhotosView(
                session: model.immichLocked, sceneID: sceneID, lockingSource: key, pairedLock: paired
            )
            .libraryErrorAlert(model)
        case let .copyEdits(opened):
            about(opened) { photo in
                PhotoEditCopyView(targets: model.editingTargets(photo)) { key, options in
                    afterwards { model.copyPhotoEdits(key, options: options) }
                }
            }
        case let .edit(opened, reverting):
            about(opened) { photo in
                PhotoEditTargetPicker(targets: model.editingTargets(photo), reverting: reverting) { target in
                    afterwards {
                        photos.point(to: target.key, in: photo)
                        if reverting {
                            model.revertImage(target)
                        } else {
                            model.editImage(target)
                        }
                    }
                    dismiss()
                }
            }
        }
    }

    private func about(_ opened: UnifiedPhoto, @ViewBuilder content: (UnifiedPhoto) -> some View) -> some View {
        ZStack {
            if let photo, !isGone(opened) {
                content(photo)
            }
        }
        .onChange(of: isGone(opened)) { dismiss() }
        .libraryErrorAlert(model)
    }

    private func isGone(_ opened: UnifiedPhoto) -> Bool {
        photos.missing || photo.map { Set($0.assets.map(\.key)).isDisjoint(with: opened.assets.map(\.key)) } ?? false
    }
}
