import SuwopShell
import SwiftUI

extension View {
    func keepsUp(_ photos: ViewerPhotos, with model: LibraryModel) -> some View {
        task(id: model.catalogSeq) { await photos.follow(model) }
            .task(id: photos.subject(in: model)) { await photos.describe(in: model) }
    }
}

struct PhotoViewer: View {
    @ObservedObject var model: LibraryModel
    @State private var photos: ViewerPhotos
    @State private var sheet: ViewerSheet?
    @State private var afterSheet: (@MainActor () -> Void)?
    @State private var chrome = true
    @State private var enlarged = false
    @State private var confirmingShare = false
    @State private var slideshow: SlideshowPhotos?
    @State private var liveText = LiveText()
    @State private var playback: PagePlayback
    @State private var burst: Burst?
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.dismiss) private var dismiss
    @Environment(\.protectionSceneID) private var inheritedSceneID
    private let navigation: GalleryNavigation?
    private let related: Bool
    private let sceneID: String

    init(model: LibraryModel, request: ViewerRequest, sceneID: String = UUID().uuidString) {
        self.model = model
        navigation = request.navigation
        related = request.source.list != nil
        self.sceneID = sceneID
        _photos = State(initialValue: ViewerPhotos(request))
        _playback = State(initialValue: PagePlayback(model))
    }

    init(
        model: LibraryModel,
        key: AssetKey,
        source: ViewerRequest.Source = .library,
        sceneID: String = UUID().uuidString
    ) {
        self.init(model: model, request: ViewerRequest(key: key, source: source), sceneID: sceneID)
    }

    private var protectionOwner: String {
        inheritedSceneID ?? sceneID
    }

    private var photo: UnifiedPhoto? {
        photos.photo(in: model)
    }

    private var playable: PageMedia? {
        guard slideshow == nil, !photos.source.isReview, let shown = photos.shown, let photo else { return nil }
        return model.pageMedia(photo, id: shown.id)
    }

    var body: some View {
        presentation
            .plays(playback, playable, in: model, isActive: scenePhase != .background)
            .task(id: model.query.map(ObjectIdentifier.init)) { await photos.open(model) }
            .keepsUp(photos, with: model)
            .remembersViewed(photos, in: model)
            .task(id: photos.subject(in: model)) { await findBurst() }
            .onChange(of: photos.neighbours, initial: true) { _, neighbours in
                model.preparePreviews([neighbours.next, neighbours.previous].compactMap(\.self))
            }
            .onChange(of: photos.shown?.id) { _, _ in
                enlarge(false)
                confirmingShare = false
                if let shown = photos.shown {
                    navigation?.reveal(shown.cursor)
                }
            }
            .onDisappear {
                model.preparePreviews([])
                model.details[photos] = nil
            }
            .photoZoomTransition(from: PhotoZoomPlace(photo: photos.shown?.id, related: related))
        #if os(macOS)
            .frame(minWidth: 640, maxWidth: .infinity, minHeight: 480, maxHeight: .infinity)
        #endif
    }

    private var presentation: some View {
        content
            .foregroundStyle(.white)
            .environment(\.colorScheme, .dark)
            .preferredColorScheme(.dark)
            .sheet(item: $sheet, onDismiss: runAfterSheet) { sheet in
                ViewerSheetContent(
                    model: model,
                    sheet: sheet,
                    photo: photo,
                    photos: photos,
                    sceneID: protectionOwner,
                    afterwards: { afterSheet = $0 }
                )
            }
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
            .libraryErrorAlert(model)
    }

    /// The photo that a slideshow ends on stays on screen.
    @ViewBuilder private var content: some View {
        if let slideshow {
            SlideshowView(model: model, photos: slideshow, at: photos.shown) { last in
                self.slideshow = nil
                if let last {
                    photos.turned(to: last, at: photos.index ?? 0)
                }
            }
        } else {
            screen
        }
    }

    /// The next photo is on screen before its playback follows.
    private var shownMotion: PageMotion? {
        playback.media?.photo == photos.shown?.id ? playback.motion : nil
    }

    private func showChrome(_ shown: Bool) {
        withAnimation(.easeInOut(duration: 0.2)) { chrome = shown }
    }

    private func enlarge(_ enlarges: Bool) {
        if enlarged != enlarges {
            enlarged = enlarges
            showChrome(!enlarges)
        }
    }

    private func runAfterSheet() {
        afterSheet?()
        afterSheet = nil
    }

    private var screen: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            if photos.missing {
                missingPhoto
            } else if let shown = photos.shown {
                ViewerPager(photos: photos, shown: shown, neighbours: photos.neighbours) { tile in
                    ViewerPhotoPage(
                        model: model,
                        photos: photos,
                        tile: tile,
                        sceneID: protectionOwner,
                        tapped: { showChrome(!chrome) },
                        zoomed: enlarge,
                        liveText: liveText,
                        playback: playback,
                        showsControls: chrome
                    )
                }
                .ignoresSafeArea()
            } else {
                ProgressView("写真を読み込み中…")
            }
        }
        .overlay {
            VStack(spacing: 8) {
                if chrome || photos.missing {
                    header.transition(.opacity)
                }
                if chrome {
                    badges.transition(.opacity)
                }
                Spacer(minLength: 0)
                footer
            }
        }
        #if os(macOS)
        .overlay { turning.opacity(chrome ? 1 : 0) }
        #else
        .background { turning.opacity(0).accessibilityHidden(true) }
        .statusBarHidden(!chrome)
        .persistentSystemOverlays(chrome ? .automatic : .hidden)
        #endif
    }

    private var missingPhoto: some View {
        ContentUnavailableView {
            Label("写真が見つかりません", systemImage: "photo")
        } description: {
            Text("写真が削除されたか、アクセス権限が変わった可能性があります。")
        } actions: {
            Button("非表示変更と再表示案内") { sheet = .hiddenPhotos }
        }
    }
}

private extension PhotoViewer {
    var badges: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 8) { badgeContents }
            VStack(alignment: .leading, spacing: 8) { badgeContents }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
    }

    @ViewBuilder var badgeContents: some View {
        if let badge = shownMotion?.badge {
            PageMotionBadge(playback: playback, title: badge.title, symbol: badge.symbol)
        }
        if let burst, let shown = photos.shown, burst.photos.contains(where: { $0.id == shown.id }) {
            BurstBadge(count: burst.photos.count) { sheet = .burst(shown.id) }
        }
    }

    func findBurst() async {
        let found = photos.source.isReview ? nil : photos.shown?.id
        let known = if let found {
            try? await model.burst(of: found)
        } else {
            Burst?.none
        }
        if !Task.isCancelled {
            burst = known
        }
    }

    var header: some View {
        HStack {
            Button { dismiss() } label: { ViewerSymbol("xmark") }
                .accessibilityLabel("写真を閉じる")
                .keyboardShortcut(.cancelAction)
                .glassEffect(.regular.interactive(), in: .circle)
            Spacer(minLength: 8)
            if photos.shown != nil {
                title
            }
            Spacer(minLength: 8)
            if photos.source.isReview {
                Color.clear.frame(width: 44, height: 44)
            } else {
                Button { sheet = photo.map(ViewerSheet.information) } label: { ViewerSymbol("info") }
                    .accessibilityLabel("写真の保存先と情報")
                    .keyboardShortcut("i")
                    .disabled(photo == nil)
                    .glassEffect(.regular.interactive(), in: .circle)
            }
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 16).padding(.vertical, 8)
    }

    var title: some View {
        VStack(spacing: 1) {
            Text(captureDate?.formatted(date: .abbreviated, time: .omitted) ?? (photo == nil ? " " : "撮影日不明"))
                .font(.subheadline.bold())
            HStack(spacing: 6) {
                if let captureDate {
                    Text(captureDate.formatted(date: .omitted, time: .shortened))
                }
                if let index = photos.index, let total = photos.total {
                    Text("\((index + 1).formatted()) / \(total.formatted())").monospacedDigit()
                }
            }.font(.caption).foregroundStyle(.secondary)
        }
        .lineLimit(1)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
        .padding(.horizontal, 16).padding(.vertical, 6)
        .glassEffect()
        .accessibilityElement(children: .combine)
    }

    var captureDate: Date? {
        photos.captureDate(in: model)
    }

    var footer: some View {
        VStack(spacing: 12) {
            if liveText.isAvailable, chrome || enlarged || liveText.isHighlighted {
                LiveTextButton(liveText: liveText)
                    .frame(maxWidth: .infinity, alignment: .trailing)
                    .padding(.horizontal, 16)
            }
            if model.isBusy, !playback.readsOriginals {
                PhotoOperationStatus(model: model).padding(.horizontal, 12)
            }
            if chrome, !photos.missing, !photos.source.isReview {
                VStack(spacing: 12) {
                    if let shown = photos.shown, let player = playback.player(on: shown.id) {
                        MovieControls(player: player).padding(.horizontal, 12)
                    }
                    if let photo {
                        VStack(spacing: 6) {
                            ViewerNotices(model: model, photo: photo, record: photos.record)
                            sources(photo)
                        }
                    }
                    ViewerFilmstrip(model: model, photos: photos)
                    ViewerActions(
                        model: model,
                        photo: photo,
                        record: photos.record,
                        sceneID: protectionOwner,
                        willPlayOriginal: playback.stop,
                        share: { confirmingShare = true },
                        present: { sheet = $0 },
                        startSlideshow: { slideshow = .init(photos.source, library: model.view?.browser) }
                    )
                    .buttonStyle(.plain)
                    .padding(.horizontal, 8).padding(.vertical, 2)
                    .glassEffect(.regular.interactive(), in: .capsule)
                }
                .transition(.opacity)
            }
        }
        .padding(.bottom, 8)
    }

    @ViewBuilder func sources(_ photo: UnifiedPhoto) -> some View {
        let choices = model.previewChoices(photo)
        if choices.count > 1 {
            PreviewSourceMenu(choices: choices, title: model.previewConnectionTitle) { chosen in
                model.choosePreview(photo, key: chosen) { photos.point(to: $0, in: photo) }
            }
            .disabled(model.isBusy)
            .padding(.horizontal, 12).padding(.vertical, 6)
            .glassEffect()
        }
    }

    var turning: some View {
        HStack {
            turn("前の写真", symbol: "chevron.left", by: -1).keyboardShortcut(.leftArrow, modifiers: [])
                .disabled(photos.neighbours.previous == nil)
            Spacer()
            turn("次の写真", symbol: "chevron.right", by: 1).keyboardShortcut(.rightArrow, modifiers: [])
                .disabled(photos.neighbours.next == nil)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 16)
    }

    func turn(_ title: String, symbol: String, by step: Int) -> some View {
        Button { photos.turn(by: step) } label: { ViewerSymbol(symbol) }
            .accessibilityLabel(title)
            .glassEffect(.regular.interactive(), in: .circle)
    }
}
