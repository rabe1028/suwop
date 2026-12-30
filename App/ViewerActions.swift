import SuwopShell
import SwiftUI

struct ViewerActions: View {
    @ObservedObject var model: LibraryModel
    let photo: UnifiedPhoto?
    let record: AssetReply?
    let sceneID: String
    let willPlayOriginal: () -> Void
    let share: () -> Void
    let present: (ViewerSheet) -> Void
    let startSlideshow: () -> Void

    private var isDisabled: Bool {
        photo.map(model.isReadOnlyPresentation) ?? true || model.isBusy
    }

    private var source: PreviewChoice? {
        photo.flatMap(model.displayedSource)
    }

    private var reachesBothLibraries: Bool {
        Set(photo.map(model.operationKeys)?.map(\.provider) ?? []).count > 1
    }

    var body: some View {
        HStack(spacing: 12) {
            if let photo, model.pairedPresentation(photo) != nil {
                pairedPlayback(photo)
            }
            Button(action: share) { ViewerSymbol("square.and.arrow.up") }
                .disabled(isDisabled).accessibilityLabel("原本ファイルを共有")
            favorite
            Menu(content: edits) { ViewerSymbol("slider.horizontal.3") }
                .disabled(isDisabled).accessibilityLabel("写真を編集")
            Menu(content: deletion) { ViewerSymbol("trash") }
                .disabled(isDisabled).accessibilityLabel("写真を削除")
        }
    }

    private func pairedPlayback(_ photo: UnifiedPhoto) -> some View {
        Button { model.play(photo) } label: { ViewerSymbol("livephoto.play") }
            .disabled(model.isBusy || model.selectedPresentation(photo) != nil)
            .accessibilityIdentifier("playDisplayedOrdinaryLivePair")
            .accessibilityLabel("Live Photo の原本を再生")
    }

    private var favorite: some View {
        let isFavorite = photo?.isFavorite == true
        return Button {
            if let info = photo.flatMap(model.info) {
                model.favorite(info, value: !isFavorite)
            }
        } label: {
            ViewerSymbol(isFavorite ? "heart.fill" : "heart").foregroundStyle(isFavorite ? .red : .white)
        }
        .disabled(isDisabled)
        .accessibilityLabel(isFavorite ? "お気に入りから削除" : "お気に入りに追加")
        .help(reachesBothLibraries ? "Apple Photos・Immich の両方に反映します" : "")
    }

    @ViewBuilder private func deletion() -> some View {
        if let photo {
            let keys = Set(model.operationKeys(photo))
            let apple = photo.assets.filter { $0.key.provider == .apple }
            let immich = photo.assets.filter { $0.key.provider == .immich }
            if !apple.isEmpty, apple.allSatisfy({ keys.contains($0.key) }) {
                Button(
                    apple.count > 1 ? "Apple 側のすべての \(apple.count) 件を削除" : "Apple Photos から削除",
                    role: .destructive
                ) { model.trashOnApple([photo]) }
            }
            if !immich.isEmpty, immich.allSatisfy({ keys.contains($0.key) }) {
                Button("Immich のゴミ箱に移す", role: .destructive) { model.trashOnImmich([photo]) }
            }
            if photo.presence == .both, photo.assets.allSatisfy({ keys.contains($0.key) }) {
                Button("両方から削除（原本一致のみ）", role: .destructive) { model.trashBoth(photo) }
            }
        }
    }
}

private extension ViewerActions {
    @ViewBuilder func edits() -> some View {
        Button("スライドショー", systemImage: "play.rectangle", action: startSlideshow)
            .accessibilityIdentifier("startSlideshow")
        if let photo, let kind = model.playbackKind(photo) {
            Button(
                kind == .live ? "Live Photo の原本を再生" : "動画の原本を再生",
                systemImage: kind == .live ? "livephoto.play" : "play"
            ) {
                willPlayOriginal()
                model.play(photo)
            }
            .accessibilityIdentifier("playOriginal")
        }
        Divider()
        if let source {
            PhotoDuplicateMenu { destination, current in
                model.duplicatePhoto(from: source.key, to: destination, current: current)
            }
            #if os(macOS)
                RawDiagnosisMenu(model: model, source: source.key, record: record)
            #endif
        }
        Button("編集をコピー", systemImage: "doc.on.doc") {
            if let photo {
                present(.copyEdits(photo))
            }
        }
        Button("この表示元へ編集をペースト", systemImage: "doc.on.clipboard") {
            if let source {
                model.pastePhotoEdits([source.key])
            }
        }.disabled(model.editClipboard == nil || source?.key.provider != .apple)
        edit("写真を編集", symbol: "slider.horizontal.3", reverting: false)
        edit("原本へ戻す", symbol: "arrow.uturn.backward", reverting: true)
        Button("この表示元の Apple Photos コピーを非表示", systemImage: "eye.slash") {
            if let source {
                model.hideOnApple([source.key]) { present(.hiddenPhotos) }
            }
        }
        .disabled(model.visibilityHideKeys(in: Set([source?.key].compactMap(\.self))).isEmpty)
        .accessibilityIdentifier("hideDisplayedApplePhoto")
        if let source, source.key.provider == .immich {
            ImmichArchivePhotoAction(
                session: model.immichArchive, key: source.key, hint: record?.archiveAction, sceneID: sceneID
            )
            lock(source)
        }
        Button("この表示元をこのアプリ内で保護", systemImage: "lock") {
            if let source {
                present(.protect(source.key))
            }
        }
        .disabled(source == nil)
        .accessibilityIdentifier("protectDisplayedSource")
    }

    func edit(_ title: String, symbol: String, reverting: Bool) -> some View {
        Button(title, systemImage: symbol) {
            if let photo {
                present(.edit(photo, reverting: reverting))
            }
        }
    }

    @ViewBuilder func lock(_ source: PreviewChoice) -> some View {
        if record?.liveCandidate == true {
            Button("写真と付随動画を一緒にロック…", systemImage: "lock") { present(.lock(source.key, paired: true)) }
                .accessibilityIdentifier("lockDisplayedImmichLivePair")
        }
        let hint = record?.visibilityAction
        let verificationRequired = hint?.writeAvailability == .verificationRequired
        Button(
            verificationRequired ? "Immich の PIN で変更可否を確認" : "この表示元を Immich でロック",
            systemImage: "lock"
        ) { present(.lock(source.key, paired: false)) }
            .disabled(hint?.canLock != true && !verificationRequired)
            .accessibilityIdentifier("lockDisplayedImmichPhoto")
        if let reason = hint?.reason {
            Text(reason.explanation)
        } else if let guidance = hint?.writeAvailability.guidance {
            Text(guidance)
        }
    }
}

struct ViewerSymbol: View {
    let name: String

    init(_ name: String) {
        self.name = name
    }

    var body: some View {
        Image(systemName: name)
            .font(.system(size: 19, weight: .medium))
            .frame(width: 44, height: 44)
            .contentShape(.circle)
    }
}
