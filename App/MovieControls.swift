import SwiftUI

extension PagePlayback {
    convenience init(_ model: LibraryModel) {
        self.init(
            describe: { [weak model] media in try? await model?.pageMotion(media) },
            load: { [weak model] media, progress in
                guard let model else { throw CancellationError() }
                return try await model.pageMovie(media, progress: progress)
            }
        )
    }
}

extension View {
    func plays(_ playback: PagePlayback, _ media: PageMedia?, in model: LibraryModel, isActive: Bool) -> some View {
        onChange(of: media, initial: true) { _, media in playback.follow(media) }
            .task(id: model.catalogSeq) { await playback.recheck() }
            .onAppear { model.shell?.playback.watch(playback) }
            .onChange(of: isActive) { _, isActive in
                if !isActive {
                    playback.pause()
                }
            }
            .onDisappear { playback.stop() }
    }
}

struct PageMotionBadge: View {
    let playback: PagePlayback
    let title: String
    let symbol: String

    var body: some View {
        if playback.motion == .live {
            Button { playback.play() } label: { label }
                .buttonStyle(.plain)
                .accessibilityLabel("Live Photo を再生")
                .accessibilityIdentifier("playLivePhoto")
        } else {
            label.accessibilityElement(children: .combine).accessibilityIdentifier("photoMotion")
        }
    }

    private var label: some View {
        Label(title, systemImage: symbol).viewerBadge()
    }
}

extension View {
    func viewerBadge() -> some View {
        font(.caption.bold())
            .padding(.horizontal, 12).padding(.vertical, 8)
            .contentShape(.capsule)
            .glassEffect(in: .capsule)
    }
}

struct PagePlaybackStatus: View {
    let playback: PagePlayback
    let showsControls: Bool

    var body: some View {
        switch playback.phase {
        case .idle where showsControls && playback.motion?.isMovie == true:
            Button { playback.play() } label: {
                Image(systemName: "play.fill").font(.system(size: 30))
                    .frame(width: 72, height: 72)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .glassEffect(.regular.interactive(), in: .circle)
            .accessibilityLabel("動画を再生")
            .accessibilityIdentifier("playPageMovie")
            .keyboardShortcut(.space, modifiers: [])
        case .idle, .ready:
            EmptyView()
        case let .loading(progress):
            HStack(spacing: 12) {
                if let progress {
                    ProgressView(value: min(1, max(0, progress))) {
                        Text("\(name)を取得中… \(progress.formatted(.percent.precision(.fractionLength(0))))")
                            .monospacedDigit()
                    }
                    .frame(maxWidth: 180)
                } else {
                    ProgressView()
                    Text("\(name)を準備中…")
                }
                Button("取り消す") { playback.stop() }
                    .accessibilityIdentifier("cancelPageMovie")
            }
            .font(.callout)
            .padding(.horizontal, 20).padding(.vertical, 12)
            .glassEffect(in: .rect(cornerRadius: 24))
            .padding(.horizontal, 24)
        case let .failed(reason):
            VStack(spacing: 12) {
                Text(reason).font(.callout).multilineTextAlignment(.center)
                Button("再試行") { playback.play() }
                    .accessibilityIdentifier("retryPageMovie")
            }
            .padding(20)
            .glassEffect(in: .rect(cornerRadius: 24))
            .padding(.horizontal, 24)
        }
    }
}

private extension PagePlaybackStatus {
    var name: String {
        playback.motion == .live ? "Live Photo " : "動画"
    }
}

struct MovieControls: View {
    @Bindable var player: MoviePlayer
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let layout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout())
        layout {
            if typeSize.isAccessibilitySize {
                position
                HStack { buttons }
            } else {
                play
                position
                sound
                loop
            }
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 12)
        .frame(maxWidth: 640)
        .glassEffect(.regular.interactive(), in: .rect(cornerRadius: 24))
    }

    @ViewBuilder private var buttons: some View {
        play
        sound
        loop
    }

    private var play: some View {
        Button { player.togglePlaying() } label: { ViewerSymbol(player.isPlaying ? "pause.fill" : "play.fill") }
            .accessibilityLabel(player.isPlaying ? "動画を一時停止" : "動画を再生")
            .accessibilityIdentifier("toggleMovie")
            .keyboardShortcut(.space, modifiers: [])
    }

    private var position: some View {
        HStack(spacing: 8) {
            Text(clock(player.time))
            Slider(
                value: Binding { min(player.time, player.duration) } set: { player.seek(to: $0) },
                in: 0 ... max(player.duration, 0.1)
            ) { Text("再生位置") } onEditingChanged: { player.scrub($0) }
                .labelsHidden()
                .disabled(player.duration == 0)
                .accessibilityValue("\(clock(player.time)) / \(clock(player.duration))")
                .accessibilityIdentifier("moviePosition")
            Text("-\(clock(max(0, player.duration - player.time)))")
                .accessibilityLabel("残り時間 \(clock(max(0, player.duration - player.time)))")
        }
        .font(.caption).monospacedDigit().lineLimit(1)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private var sound: some View {
        Button { player.isMuted.toggle() } label: {
            ViewerSymbol(player.isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill")
        }
        .accessibilityLabel(player.isMuted ? "消音を解除" : "消音")
        .accessibilityIdentifier("muteMovie")
    }

    private var loop: some View {
        Button { player.repeats.toggle() } label: {
            ViewerSymbol("repeat").foregroundStyle(player.repeats ? Color.accentColor : .white)
        }
        .accessibilityLabel("動画をループ")
        .accessibilityAddTraits(player.repeats ? .isSelected : [])
        .accessibilityIdentifier("repeatMovie")
    }

    private func clock(_ seconds: Double) -> String {
        Duration.seconds(seconds.rounded(.down)).formatted(
            .time(pattern: seconds >= 3600 ? .hourMinuteSecond : .minuteSecond)
        )
    }
}
