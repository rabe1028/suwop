import SuwopShell
import SwiftUI

struct PhotoViewer: View {
    @ObservedObject var model: LibraryModel
    @State private var cursor: PhotoViewerCursor
    @State private var showInfo = false
    @State private var showingTransferHistory = false
    @State private var chrome = true
    @State private var confirmingShare = false
    @State private var choosingEdit = false
    @State private var pendingEdit: EditingTarget?
    @State private var reverting = false
    @State private var copyingEdits = false
    @State private var pendingCopy: (AssetKey, EditCopyOptions)?
    @State private var showVisibility = false
    @State private var protectedSource: AssetKey?
    @State private var lockingSource: AssetKey?
    @State private var pairLockingSource: AssetKey?
    @State private var seek: Cursor?
    @State private var neighbors: [PhotoTile] = []
    @State private var sourceRecord: AssetReply?
    @State private var pageSeq: Int64?
    @State private var index: Int64?
    @State private var total: Int64?
    @State private var request = UUID()
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var dynamicTypeSize
    @ScaledMetric(relativeTo: .title2) private var actionWidth: CGFloat = 44
    @Environment(\.protectionSceneID) private var inheritedSceneID
    private let collection: AlbumKey?
    private let sceneID: String
    private let organizationReview: Bool
    private var protectionOwner: String {
        inheritedSceneID ?? sceneID
    }

    init(
        model: LibraryModel,
        key: AssetKey,
        collection: AlbumKey? = nil,
        sceneID: String = UUID().uuidString,
        organizationReview: Bool = false
    ) {
        self.model = model
        self.collection = collection
        self.sceneID = sceneID
        self.organizationReview = organizationReview
        _cursor = State(initialValue: PhotoViewerCursor(anchor: key))
    }

    private var photo: UnifiedPhoto? {
        guard let detail = model.detail, detail.id == seek?.id else { return nil }
        return UnifiedPhoto(assets: detail.members, presence: detail.presence)
    }

    private var position: Int {
        neighbors.firstIndex { $0.id == seek?.id } ?? 0
    }
}

private extension PhotoViewer {
    func specification() -> BrowserOptions {
        if let collection {
            return .init(filter: .all, query: "", sort: .newest, source: .album(collection))
        }
        let all = BrowserOptions(filter: .all, query: "", sort: .newest)
        return organizationReview ? all : model.view?.browser ?? all
    }

    func locate(_ query: LibraryQuery, spec: BrowserOptions) async throws -> AnchorReply {
        if let seek, let pageSeq, pageSeq == model.catalogSeq, let index {
            return AnchorReply(cursor: seek, position: .init(index: index, seq: pageSeq), seq: pageSeq)
        }
        let anchor = try await query.viewerAnchor(.init(grouping: .all, key: cursor.anchor, spec: spec))
        if anchor.cursor == nil, let seek, let replacement = try await query.successor(of: seek, spec: spec) {
            return try await query.viewerAnchor(.init(grouping: .all, key: replacement.preview.key, spec: spec))
        }
        return anchor
    }

    func load() async {
        guard let query = model.query else { return }
        let spec = specification()
        do {
            let anchor = try await locate(query, spec: spec)
            try Task.checkCancellation()
            guard let point = anchor.cursor else { model.detail = nil
                neighbors = []
                return
            }
            let page = try await query.viewerPage(.init(after: 3, before: 3, cursor: point, spec: spec))
            let detail = try await query.photoDetail(.init(id: point.id))
            let count: Int64
            if pageSeq == page.seq, let total {
                count = total
            } else {
                let layout = try await query.layout(.init(grouping: .all, spec: spec))
                try Task.checkCancellation()
                guard layout.seq == page.seq else { pageSeq = nil
                    request = UUID()
                    return
                }
                count = layout.total
            }
            var record: AssetReply?
            if let choice = detail.previewChoices.first(where: \.selected) {
                record = try await query.assetRecord(.init(key: choice.key))
            }
            try Task.checkCancellation()
            guard anchor.seq == page.seq else { pageSeq = nil
                request = UUID()
                return
            }
            model.detail = detail
            sourceRecord = record
            seek = point
            neighbors = page.items
            index = anchor.position?.index
            total = count
            pageSeq = page.seq
            if let photo {
                cursor.remember(photo)
            }
        } catch {
            if !Task.isCancelled {
                model.detail = nil
                model.errorMessage = error.userFacingMessage
            }
        }
    }
}

extension PhotoViewer {
    var body: some View {
        VStack(spacing: 0) {
            if chrome {
                header
            }
            if let photo {
                ZoomablePhoto(photo: photo, model: model, sceneID: protectionOwner, move: move) {
                    withAnimation { chrome.toggle() }
                }
                .id(seek?.id)
                .overlay(alignment: .bottom) {
                    if model.isBusy {
                        GeometryReader { geometry in
                            VStack {
                                Spacer(minLength: 0)
                                PhotoOperationStatus(model: model)
                                    .frame(maxHeight: max(0, geometry.size.height - 24))
                                    .padding(12)
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    }
                }
                if chrome, !organizationReview {
                    if model.selectedPresentation(photo) != nil {
                        Text("表示のみ — この表示元の共有・編集・再生・転送はできません。")
                            .font(.caption).padding(.horizontal).accessibilityIdentifier("ordinarySelectedReadOnly")
                    }
                    if model.pairedPresentation(photo) != nil {
                        Text("表示と Live Photo の再生のみ。共有・編集・転送はできません。")
                            .font(.caption).padding(.horizontal).accessibilityIdentifier("ordinaryLivePairReadOnly")
                    }
                    actions(photo)
                }
            } else {
                ContentUnavailableView(
                    "写真が見つかりません",
                    systemImage: "photo",
                    description: Text("写真が削除されたか、アクセス権限が変わった可能性があります。")
                )
                Button("非表示変更と再表示案内") { showVisibility = true }
            }
        }.background(.black).foregroundStyle(.white).preferredColorScheme(.dark)
            .task(id: "\(model.catalogSeq)|\(model.thumbnailGeneration)|\(cursor.anchor.id)|\(request)") { await load()
            }
            .onDisappear {
                if collection == nil, !organizationReview {
                    model.galleryNavigation.returnCursor = seek
                }
            }
            .sheet(
                isPresented: $showInfo,
                onDismiss: { showingTransferHistory = false },
                content: {
                    // The sheet must survive detail reloads and moves.
                    if showingTransferHistory {
                        TransfersView(model: model)
                    } else if let photo {
                        PhotoInfo(photo: photo, model: model) { showingTransferHistory = true }
                    }
                }
            )
            .sheet(isPresented: $showVisibility) { AppleVisibilityView(model: model) }
            .sheet(item: $pairLockingSource) { key in
                ImmichLockedPhotosView(
                    session: model.immichLocked,
                    sceneID: protectionOwner,
                    lockingSource: key,
                    pairedLock: true
                )
            }
            .sheet(item: $lockingSource) { key in
                ImmichLockedPhotosView(session: model.immichLocked, sceneID: protectionOwner, lockingSource: key)
            }
            .sheet(item: $protectedSource) { key in
                ProtectedPhotosView(session: model.protection, sceneID: protectionOwner, protectingKeys: [key])
            }
            .sheet(
                isPresented: $copyingEdits,
                onDismiss: {
                    if let pendingCopy {
                        self.pendingCopy = nil
                        model.copyPhotoEdits(pendingCopy.0, options: pendingCopy.1)
                    }
                },
                content: {
                    if let photo {
                        PhotoEditCopyView(targets: model.editingTargets(photo)) { key, options in
                            pendingCopy = (key, options)
                        }
                    }
                }
            )
            .sheet(
                isPresented: $choosingEdit,
                onDismiss: {
                    if let target = pendingEdit {
                        pendingEdit = nil
                        if let photo {
                            cursor.point(to: target.key, in: photo)
                        }
                        if reverting {
                            model.revertImage(target)
                        } else {
                            model.editImage(target)
                        }
                    }
                },
                content: {
                    if let photo {
                        PhotoEditTargetPicker(targets: model.editingTargets(photo), reverting: reverting) { target in
                            pendingEdit = target
                            choosingEdit = false
                        }
                    }
                }
            )
            .confirmationDialog("共有する内容", isPresented: $confirmingShare, titleVisibility: .visible) {
                if let photo {
                    Button("この表示元の現在の内容を共有") { model.shareCurrentImage(photo) }
                    Button("位置情報を除いて共有") { model.shareCurrentImages([photo], removeLocation: true) }
                    Button("原本を共有") { model.share([photo]) }
                }
            } message: {
                Text("""
                現在の内容は表示元の編集を反映します。対応を確認できない編集は、原本に置き換えずお知らせします。
                Immichの編集済み静止画は、1,600万画素以内のSDR画像の切り抜き・90度回転・反転に対応します。
                位置情報を除く場合は再書き出しします。原本には位置情報などのメタデータ、Live Photoの動画、RAWが含まれます。
                """)
            }
            .libraryErrorAlert(model, active: !showInfo)
        #if os(macOS)
            .frame(minWidth: 700, minHeight: 580)
        #endif
    }

    private func actions(_ photo: UnifiedPhoto) -> some View {
        VStack(spacing: 8) {
            PreviewSourceMenu(
                choices: model.previewChoices(photo),
                title: model.previewConnectionTitle
            ) { chosen in
                model.choosePreview(photo, key: chosen) { cursor.point(to: $0, in: photo) }
            }
            .disabled(model.isBusy)
            if !model.isReadOnlyPresentation(photo), Set(model.operationKeys(photo).map(\.provider)).count > 1 {
                Text("お気に入りは Apple Photos・Immich の両方に反映します").font(.caption).foregroundStyle(.secondary)
            }
            Group {
                if dynamicTypeSize.isAccessibilitySize {
                    wrappedActions(photo)
                } else {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 28) {
                            previousPhoto
                            Spacer()
                            mediaActions(photo)
                            Spacer()
                            nextPhoto
                        }
                        wrappedActions(photo)
                    }
                }
            }.font(.title2)
        }.padding()
    }

    private func wrappedActions(_ photo: UnifiedPhoto) -> some View {
        VStack(spacing: 16) {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: actionWidth), spacing: 16)], spacing: 16) {
                mediaActions(photo)
            }
            HStack {
                previousPhoto
                Spacer()
                nextPhoto
            }
        }
    }

    private var previousPhoto: some View {
        Button { move(-1) } label: { Image(systemName: "chevron.left") }.disabled(position == 0)
            .accessibilityLabel("前の写真")
            .keyboardShortcut(.leftArrow, modifiers: [])
    }

    private var nextPhoto: some View {
        Button { move(1) } label: { Image(systemName: "chevron.right") }
            .disabled(position + 1 >= neighbors.count)
            .accessibilityLabel("次の写真")
            .keyboardShortcut(.rightArrow, modifiers: [])
    }

    @ViewBuilder private func mediaActions(_ photo: UnifiedPhoto) -> some View {
        if let kind = model.playbackKind(photo) {
            Button { model.play(photo) } label: {
                Image(systemName: kind == .live ? "livephoto.play" : "play.circle")
            }
            .disabled(model.isBusy || model.selectedPresentation(photo) != nil)
            .accessibilityIdentifier(model
                .pairedPresentation(photo) != nil ? "playDisplayedOrdinaryLivePair" : "playOriginal")
            .accessibilityLabel(kind == .live ? "Live Photo の原本を再生" : "動画の原本を再生")
        }
        Button { confirmingShare = true } label: { Image(systemName: "square.and.arrow.up") }
            .disabled(model.isBusy || model.isReadOnlyPresentation(photo)).accessibilityLabel("原本ファイルを共有")
        Menu {
            if let source = model.displayedSource(photo) {
                PhotoDuplicateMenu { destination, current in
                    model.duplicatePhoto(from: source.key, to: destination, current: current)
                }
            }
            Button("編集をコピー", systemImage: "doc.on.doc") { copyingEdits = true }
            Button("この表示元へ編集をペースト", systemImage: "doc.on.clipboard") {
                if let source = model.displayedSource(photo) {
                    model.pastePhotoEdits([source.key])
                }
            }.disabled(model.editClipboard == nil || model.displayedSource(photo)?.key.provider != .apple)
            Button("写真を編集", systemImage: "slider.horizontal.3") {
                reverting = false
                choosingEdit = true
            }
            Button("原本へ戻す", systemImage: "arrow.uturn.backward") {
                reverting = true
                choosingEdit = true
            }
            Button("この表示元の Apple Photos コピーを非表示", systemImage: "eye.slash") {
                if let source = model.displayedSource(photo) {
                    model.hideOnApple([source.key]) { showVisibility = true }
                }
            }
            .disabled(model
                .visibilityHideKeys(in: Set([model.displayedSource(photo)?.key].compactMap(\.self)))
                .isEmpty)
            .accessibilityIdentifier("hideDisplayedApplePhoto")
            immichArchiveAction(photo)
            immichLockAction(photo)
            Button("この表示元をこのアプリ内で保護", systemImage: "lock") {
                protectedSource = model.displayedSource(photo)?.key
            }.disabled(model.displayedSource(photo) == nil)
                .accessibilityIdentifier("protectDisplayedSource")
        } label: { Image(systemName: "slider.horizontal.3") }
            .disabled(model.isBusy || model.isReadOnlyPresentation(photo)).accessibilityLabel("写真を編集")
        Button {
            if let info = model.info(photo) {
                model.favorite(info, value: !photo.isFavorite)
            }
        } label: {
            Image(systemName: photo.isFavorite ? "heart.fill" : "heart")
        }
        .foregroundStyle(photo.isFavorite ? Color.red : .white)
        .disabled(model.isBusy || model.isReadOnlyPresentation(photo))
        .accessibilityLabel(photo.isFavorite ? "お気に入りから削除" : "お気に入りに追加")
    }

    @ViewBuilder private func immichArchiveAction(_ photo: UnifiedPhoto) -> some View {
        if let source = model.displayedSource(photo), source.key.provider == .immich {
            ImmichArchivePhotoAction(
                session: model.immichArchive,
                key: source.key,
                hint: sourceRecord?.archiveAction,
                sceneID: protectionOwner
            )
        }
    }

    @ViewBuilder private func immichLockAction(_ photo: UnifiedPhoto) -> some View {
        if let source = model.displayedSource(photo), source.key.provider == .immich {
            if sourceRecord?.liveCandidate == true {
                Button("写真と付随動画を一緒にロック…", systemImage: "lock") { pairLockingSource = source.key }
                    .accessibilityIdentifier("lockDisplayedImmichLivePair")
            }
            let hint = sourceRecord?.visibilityAction
            let verificationRequired = hint?.writeAvailability == .verificationRequired
            Button(
                verificationRequired ? "Immich の PIN で変更可否を確認" : "この表示元を Immich でロック",
                systemImage: "lock"
            ) { lockingSource = source.key }
                .disabled(hint?.canLock != true && !verificationRequired)
                .accessibilityIdentifier("lockDisplayedImmichPhoto")
            if let reason = hint?.reason {
                Text(reason.explanation)
            } else if let guidance = hint?.writeAvailability.guidance {
                Text(guidance)
            }
        }
    }
}

private extension PhotoViewer {
    var header: some View {
        HStack {
            Button { dismiss() } label: { Image(systemName: "xmark") }.accessibilityLabel("写真を閉じる")
            Spacer()
            VStack(spacing: 2) {
                Text(photo.flatMap { model.displayedSource($0)?.capturedAt }?
                    .formatted(date: .abbreviated, time: .shortened) ?? "撮影日不明")
                    .font(.subheadline.bold())
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                if let index, let total {
                    Text("\(index + 1) / \(total)").font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            if !organizationReview {
                Button { showInfo = true } label: { Image(systemName: "info.circle") }.accessibilityLabel("写真の保存先と情報")
            }
        }.font(.title3).padding()
    }

    func move(_ step: Int) {
        let next = position + step
        guard neighbors.indices.contains(next), !organizationReview else { return }
        let target = neighbors[next]
        cursor = PhotoViewerCursor(anchor: target.preview.key)
        index = index.map { $0 + Int64(step) }
        seek = target.cursor
        sourceRecord = nil
        request = UUID()
    }
}

private struct ZoomablePhoto: View {
    let photo: UnifiedPhoto
    @ObservedObject var model: LibraryModel
    let sceneID: String
    let move: (Int) -> Void
    let toggleChrome: () -> Void
    @State private var image: PlatformImage?
    @State private var imageIdentifier = ""
    @State private var placeholder: PlatformImage?
    @State private var placeholderIdentifier = ""
    @State private var error: String?
    @State private var retry = UUID()
    @State private var scale: CGFloat = 1
    @State private var settledScale: CGFloat = 1
    @State private var offset = CGSize.zero
    @State private var settledOffset = CGSize.zero
    var body: some View {
        GeometryReader { geometry in
            ZStack {
                if let proof = model.selectedPresentation(photo) {
                    OrdinarySelectedRasterView(
                        session: model.ordinarySelected,
                        key: proof.key,
                        sceneID: sceneID,
                        kind: .preview
                    ) { image in
                        renderedImage(image, size: geometry.size)
                            .accessibilityIdentifier("ordinarySelectedPreview")
                    }
                } else if let proof = model.pairedPresentation(photo) {
                    OrdinaryLivePairRasterView(
                        session: model.ordinaryLivePairImages,
                        key: proof.parentKey,
                        sceneID: sceneID,
                        kind: .preview
                    ) { image in
                        renderedImage(image, size: geometry.size).accessibilityIdentifier("ordinaryLivePairPreview")
                    }
                } else if let image, imageIdentifier == model.previewIdentifier(photo) {
                    renderedImage(image, size: geometry.size)
                } else if let error {
                    ContentUnavailableView {
                        Label("写真を読み込めません", systemImage: "exclamationmark.triangle")
                    } description: { Text(error) } actions: { Button("再試行") { retry = UUID() } }
                } else if let placeholder, placeholderIdentifier == model.previewIdentifier(photo) {
                    // The grid raster stands in until the full preview arrives.
                    platformImage(placeholder).resizable().scaledToFit()
                        .frame(width: geometry.size.width, height: geometry.size.height)
                        .overlay { ProgressView().tint(.white) }
                        .accessibilityLabel("写真を読み込み中…")
                } else {
                    ProgressView("写真を読み込み中…")
                }
            }.frame(maxWidth: .infinity, maxHeight: .infinity).clipped()
        }.task(id: "\(model.previewIdentifier(photo))|\(retry)") {
            image = nil
            placeholder = nil
            guard !model.isReadOnlyPresentation(photo) else { return }
            let identifier = model.previewIdentifier(photo)
            error = nil
            scale = 1
            settledScale = 1
            offset = .zero
            settledOffset = .zero
            let cached = await model.cachedThumbnail(photo)
            if let cached, !Task.isCancelled, identifier == model.previewIdentifier(photo) {
                placeholderIdentifier = identifier
                placeholder = cached
            }
            do { let loaded = try await model.preview(photo)
                try Task.checkCancellation()
                guard identifier == model.previewIdentifier(photo) else { throw CancellationError() }
                imageIdentifier = identifier
                image = loaded
            } catch is CancellationError {
                // Navigation cancellation is silent. A still-current request
                // rejected by fresh authority must not leave an endless spinner.
                if !Task.isCancelled, identifier == model.previewIdentifier(photo) {
                    error = PreviewLoadError.accessChanged.userFacingMessage
                }
            } catch {
                if !Task.isCancelled {
                    self.error = error.userFacingMessage
                }
            }
        }
    }

    private func renderedImage(_ image: PlatformImage, size: CGSize) -> some View {
        platformImage(image).resizable().scaledToFit().frame(
            width: size.width,
            height: size.height
        )
        .scaleEffect(scale).offset(offset)
        .gesture(MagnificationGesture().onChanged { scale = min(6, max(1, settledScale * $0))
            offset = bounded(offset, size: size, image: image)
        }
        .onEnded { _ in settledScale = scale
            offset = bounded(offset, size: size, image: image)
            settledOffset = offset
        })
        .simultaneousGesture(DragGesture().onChanged { value in
            if scale > 1 {
                offset = bounded(
                    CGSize(
                        width: settledOffset.width + value.translation.width,
                        height: settledOffset.height + value.translation.height
                    ),
                    size: size,
                    image: image
                )
            }
        }.onEnded { value in
            let horizontal = abs(value.translation.width) > abs(value.translation.height) * 1.3
            if scale > 1 {
                settledOffset = offset
            } else if abs(value.translation.width) > 45, horizontal {
                move(value.translation.width < 0 ? 1 : -1)
            }
        })
        .onTapGesture(count: 2) {
            withAnimation { scale = scale > 1 ? 1 : 2.5
                settledScale = scale
                offset = .zero
                settledOffset = .zero
            }
        }.onTapGesture { toggleChrome() }
        .accessibilityLabel(model.displayedSource(photo)?.name ?? photo.name)
        .accessibilityIdentifier("photoPreview")
        .accessibilityAction(named: "拡大・縮小") { scale = scale > 1 ? 1 : 2.5
            settledScale = scale
            offset = .zero
            settledOffset = .zero
        }
    }

    private func bounded(_ value: CGSize, size: CGSize, image: PlatformImage) -> CGSize {
        guard image.size.width > 0, image.size.height > 0 else { return .zero }
        let fit = min(size.width / image.size.width, size.height / image.size.height)
        let width = max(0, (image.size.width * fit * scale - size.width) / 2)
        let height = max(0, (image.size.height * fit * scale - size.height) / 2)
        return CGSize(width: min(width, max(-width, value.width)), height: min(height, max(-height, value.height)))
    }
}
