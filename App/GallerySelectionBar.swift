import SuwopShell
import SwiftUI

struct GallerySelectionBar: View {
    @ObservedObject var model: LibraryModel
    let spec: () -> BrowserOptions?
    let open: (ViewerRequest) -> Void
    @State private var confirmingShare = false
    @State private var destination: TransferTarget?

    private var actions: [SelectionAction] {
        model.selection.actions
    }

    var body: some View {
        HStack(spacing: 20) {
            Button("原本ファイルを共有", systemImage: "square.and.arrow.up") { confirmingShare = true }
                .disabled(!actions.contains(.share))
            Button("お気に入りに追加", systemImage: "heart") { favorite(true) }
                .disabled(!actions.contains(.favorite))
            Text("\(model.selection.photos) 件を選択").font(.subheadline).monospacedDigit()
                .frame(maxWidth: .infinity)
                .accessibilityIdentifier("gallerySelectionCount")
            deletion
            more
        }
        .labelStyle(.iconOnly).font(.title3)
        .disabled(model.isBusy || model.gallerySelectionPending)
        .padding(.horizontal, 20).padding(.vertical, 10)
        .confirmationDialog("原本ファイルを共有", isPresented: $confirmingShare, titleVisibility: .visible) {
            Button("\(model.selection.photos) 件の原本を共有") { model.applySelection("share") }
            Button("現在の内容を共有") { model.applySelection("shareCurrentImages", ["removeLocation": .bool(false)]) }
                .disabled(!actions.contains(.shareCurrent))
            Button("位置情報を除いて共有") { model.applySelection("shareCurrentImages", ["removeLocation": .bool(true)]) }
                .disabled(!actions.contains(.shareCurrent))
        } message: { Text("元の形式で共有します。位置情報などのメタデータ、Live Photo の動画、RAW 原本を含みます。") }
        .confirmationDialog(
            "選択した写真を転送",
            isPresented: Binding(
                get: { destination != nil },
                set: {
                    if !$0 {
                        destination = nil
                    }
                }
            ),
            titleVisibility: .visible
        ) {
            if let destination, let connection = destination.connection {
                Button("原本をコピー") { transfer(to: connection, intent: .copy) }
                if destination.acceptsMove {
                    Button("コピーして移動を準備") { transfer(to: connection, intent: .move) }
                }
            }
        } message: {
            Text("コピー後も元の写真は残ります。移動は転送履歴で確認して完了します。")
        }
    }

    private var deletion: some View {
        Menu("選択した写真を削除", systemImage: "trash") {
            if actions.contains(.trashApple) {
                Button("選択した Apple 側のすべてのコピーを削除", role: .destructive) { model.applySelection("trashApple") }
            }
            if actions.contains(.trashImmich) {
                Button("Immich のゴミ箱に移す", role: .destructive) { model.applySelection("trashImmich") }
            }
            if actions.contains(.trashBoth) {
                Button("両方から削除（原本一致のみ）", role: .destructive) { model.applySelection("trashBoth") }
                    .accessibilityIdentifier("trashSelectedBoth")
            }
        }
        .disabled(!actions.contains(.trashApple) && !actions.contains(.trashImmich) && !actions.contains(.trashBoth))
    }

    private var more: some View {
        Menu(actions.contains(.clear) ? "選択した写真の操作" : "写真の操作", systemImage: "ellipsis.circle") {
            Button(
                actions.contains(.clear) ? "選択した写真のスライドショー" : "すべての写真のスライドショー",
                systemImage: "play.rectangle",
                action: startSlideshow
            )
            .accessibilityIdentifier("startSlideshow")
            if model.canTransfer, actions.contains(.transfer) {
                Menu("転送先を選択", systemImage: "arrow.left.arrow.right") {
                    ForEach(model.transferTargets.filter { $0.connection != nil }, id: \.connection) { target in
                        if let connection = target.connection {
                            Button(model.contextualConnectionTitle(connection)) { destination = target }
                        }
                    }
                }
            }
            if actions.contains(.favorite) {
                Button("お気に入りから削除", systemImage: "heart.slash") { favorite(false) }
            }
            if actions.contains(.hideApple) {
                Button("選択した Apple Photos のコピーを非表示", systemImage: "eye.slash") { model.applySelection("hideApple") }
                    .accessibilityIdentifier("hideSelectedApplePhotos")
            }
            if actions.contains(.pasteEdits) {
                Button("Apple 側のすべてのコピーに編集をペースト", systemImage: "doc.on.clipboard") {
                    model.applySelection("pasteEdits")
                }
            }
            if actions.contains(.clear) {
                Button("選択を解除", systemImage: "xmark.circle") { model.clearGallerySelection() }
            }
        }
    }

    private func startSlideshow() {
        Task {
            if let spec = spec(), let request = await model.slideshow(ofSelected: spec) {
                open(request)
            }
        }
    }

    private func favorite(_ value: Bool) {
        model.applySelection("favorite", ["value": .bool(value)])
    }

    private func transfer(to destination: GalleryDestinationKey, intent: TransferIntent) {
        do {
            try model.applySelection("copy", [
                "destination": .from(destination),
                "intent": .from(intent),
                "now": .number(Date().timeIntervalSince1970),
            ])
            model.showTransfers = true
        } catch { model.errorMessage = error.userFacingMessage }
    }
}

struct GallerySelectionToolbar: ToolbarContent {
    let model: LibraryModel
    let window: () -> PhotoWindow?
    /// Photos to choose from when none are in the window.
    var related: [PhotoTile] = []
    @Binding var selecting: Bool

    var body: some ToolbarContent {
        if selecting {
            ToolbarItem(placement: .cancellationAction) {
                Button("すべて選択") {
                    guard let window = window() else { return }
                    if window.layout?.total == 0 {
                        model.select(related, selected: true)
                    } else {
                        model.selectAll(in: window)
                    }
                }.modifier(DisabledWithoutPhotos(model: model, window: related.isEmpty ? window : { nil }))
            }
        }
        ToolbarItem(placement: .primaryAction) {
            Button(selecting ? "キャンセル" : "選択") { selecting.toggle() }
                .accessibilityIdentifier("selectPhotos")
                .modifier(DisabledWithoutPhotos(model: model, window: selecting || !related.isEmpty ? { nil } : window))
        }
    }
}

/// Any change to one toolbar button rebuilds its neighbours and their menus,
/// so a library that is still being read does not count as empty.
private struct DisabledWithoutPhotos: ViewModifier {
    @ObservedObject var model: LibraryModel
    let window: () -> PhotoWindow?

    func body(content: Content) -> some View {
        content.disabled(!model.isBusy && window()?.layout?.total == 0)
    }
}
