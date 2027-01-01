import SuwopShell
import SwiftUI

enum SlideshowEffect: String, CaseIterable {
    case none, dissolve, slide

    var title: String {
        switch self {
        case .none: "なし"
        case .dissolve: "ディゾルブ"
        case .slide: "スライド"
        }
    }

    func reduced(_ reducesMotion: Bool) -> Self {
        reducesMotion ? .none : self
    }

    var animation: Animation? {
        switch self {
        case .none: nil
        case .dissolve: .easeInOut(duration: 0.8)
        case .slide: .easeInOut(duration: 0.5)
        }
    }

    func transition(forward: Bool) -> AnyTransition {
        switch self {
        case .none: .identity
        case .dissolve: .opacity
        case .slide:
            .asymmetric(
                insertion: .move(edge: forward ? .trailing : .leading),
                removal: .move(edge: forward ? .leading : .trailing)
            )
        }
    }
}

struct SlideshowView: View {
    private struct Beat: Equatable {
        let slide: Int?
        let seconds: Int
        let isRunning: Bool
    }

    private struct Attention: Equatable {
        let showsControls: Bool
        let isPlaying: Bool
        let hasSlide: Bool
    }

    private struct Access: Equatable {
        let catalog: Int64
        let photos: UUID
        let isVisible: Bool
    }

    @ObservedObject var model: LibraryModel
    /// Gets the last photo that was on screen.
    let finish: (PhotoTile?) -> Void
    @State private var show: Slideshow
    @State private var showsControls = true
    @State private var holder = UUID()
    @AppStorage("slideshowSeconds") private var seconds = 5
    @AppStorage("slideshowEffect") private var effect = SlideshowEffect.dissolve
    @AppStorage("slideshowRepeats") private var repeats = false
    @Environment(\.accessibilityReduceMotion) private var reducesMotion
    @Environment(\.accessibilityVoiceOverEnabled) private var speaks
    @Environment(\.scenePhase) private var scenePhase

    init(
        model: LibraryModel, photos: SlideshowPhotos, at tile: PhotoTile?, finish: @escaping (PhotoTile?) -> Void
    ) {
        self.model = model
        self.finish = finish
        _show = State(initialValue: Slideshow(photos, at: tile, model: model))
    }

    private var isRunning: Bool {
        show.isPlaying && show.visible != nil && scenePhase == .active
    }

    private var hasControls: Bool {
        showsControls || !show.isPlaying || speaks
    }

    var body: some View {
        screen
            .foregroundStyle(.white)
            .environment(\.colorScheme, .dark)
            .preferredColorScheme(.dark)
            .task { show.begin() }
            .onChange(of: repeats, initial: true) { _, repeats in show.repeats = repeats }
            .task(id: Beat(slide: show.slide?.number, seconds: seconds, isRunning: isRunning)) { await turn() }
            .task(id: Attention(
                showsControls: showsControls, isPlaying: show.isPlaying, hasSlide: show.slide != nil
            )) { await hideControls() }
            .task(id: Access(
                catalog: model.catalogSeq, photos: model.thumbnailGeneration, isVisible: show.visible != nil
            )) { await show.recheck() }
            .onChange(of: isRunning, initial: true) { _, isRunning in ScreenAwake.shared.hold(holder, isRunning) }
            .onChange(of: show.isOver && show.slide == nil) { _, nothingRemains in
                if nothingRemains {
                    finish(nil)
                }
            }
            .onDisappear {
                ScreenAwake.shared.hold(holder, false)
                show.stop()
            }
        #if os(iOS)
            .statusBarHidden(!hasControls)
            .persistentSystemOverlays(hasControls ? .automatic : .hidden)
        #else
            .frame(minWidth: 640, maxWidth: .infinity, minHeight: 480, maxHeight: .infinity)
        #endif
    }

    private var screen: some View {
        ZStack {
            Color.black
            picture
            if let failure = show.failure {
                ContentUnavailableView {
                    Label("写真を読み込めません", systemImage: "exclamationmark.triangle")
                } description: { Text(failure) } actions: { Button("再試行") { show.retry() } }
            } else if show.visible == nil {
                ProgressView("写真を読み込み中…")
            }
        }
        .contentShape(.rect)
        .onTapGesture { withAnimation(.easeInOut(duration: 0.2)) { showsControls.toggle() } }
        .ignoresSafeArea()
        .overlay {
            SlideshowControls(
                show: show, seconds: $seconds, effect: $effect, repeats: $repeats, reducesMotion: reducesMotion
            ) { finish(show.slide?.tile) }
                .opacity(hasControls ? 1 : 0)
                .allowsHitTesting(hasControls)
        }
    }

    private var picture: some View {
        let effect = effect.reduced(reducesMotion)
        return ZStack {
            if show.failure == nil, let slide = show.visible {
                platformImage(slide.image).resizable().scaledToFit()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel(slide.tile.spokenTitle)
                    .accessibilityIdentifier("slideshowPhoto")
                    .id(slide.tile.id)
                    .transition(effect.transition(forward: show.goesForward))
            }
        }
        .animation(effect.animation, value: show.visible?.tile.id)
    }

    private func turn() async {
        guard isRunning else { return }
        try? await Task.sleep(for: .seconds(seconds))
        if !Task.isCancelled {
            show.move(by: 1)
        }
    }

    private func hideControls() async {
        guard showsControls, show.isPlaying, show.slide != nil else { return }
        try? await Task.sleep(for: .seconds(3))
        if !Task.isCancelled {
            withAnimation(.easeInOut(duration: 0.2)) { showsControls = false }
        }
    }
}

private struct SlideshowControls: View {
    let show: Slideshow
    @Binding var seconds: Int
    @Binding var effect: SlideshowEffect
    @Binding var repeats: Bool
    let reducesMotion: Bool
    let close: () -> Void

    var body: some View {
        VStack {
            HStack {
                Button(action: close) { ViewerSymbol("xmark") }
                    .accessibilityLabel("スライドショーを終了")
                    .accessibilityIdentifier("endSlideshow")
                    .keyboardShortcut(.cancelAction)
                    .glassEffect(.regular.interactive(), in: .circle)
                Spacer()
                Menu(content: settings) { ViewerSymbol("ellipsis") }
                    .accessibilityLabel("スライドショーの設定")
                    .accessibilityIdentifier("slideshowSettings")
                    .glassEffect(.regular.interactive(), in: .circle)
            }
            Spacer(minLength: 0)
            HStack(spacing: 24) {
                Button { show.move(by: -1) } label: { ViewerSymbol("backward.end.fill") }
                    .accessibilityLabel("前の写真")
                    .keyboardShortcut(.leftArrow, modifiers: [])
                Button { show.togglePlaying() } label: { ViewerSymbol(show.isPlaying ? "pause.fill" : "play.fill") }
                    .accessibilityLabel(show.isPlaying ? "一時停止" : "再生")
                    .accessibilityIdentifier("playSlideshow")
                    .keyboardShortcut(.space, modifiers: [])
                Button { show.move(by: 1) } label: { ViewerSymbol("forward.end.fill") }
                    .accessibilityLabel("次の写真")
                    .keyboardShortcut(.rightArrow, modifiers: [])
            }
            .padding(.horizontal, 12).padding(.vertical, 2)
            .glassEffect(.regular.interactive(), in: .capsule)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 16).padding(.vertical, 8)
    }

    @ViewBuilder private func settings() -> some View {
        Picker("1枚の表示時間", systemImage: "timer", selection: $seconds) {
            ForEach([3, 5, 10], id: \.self) { Text("\($0) 秒").tag($0) }
        }
        .pickerStyle(.menu)
        Picker("切り替え効果", systemImage: "square.on.square", selection: $effect) {
            ForEach(SlideshowEffect.allCases, id: \.self) { Text($0.title).tag($0) }
        }
        .pickerStyle(.menu)
        .disabled(reducesMotion)
        Toggle("繰り返す", systemImage: "repeat", isOn: $repeats)
    }
}
