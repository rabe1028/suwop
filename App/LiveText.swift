import Foundation
import Observation
import VisionKit

/// Whether the photo on screen has text, codes or subjects, and whether they stand out.
@Observable @MainActor final class LiveText {
    private(set) var isAvailable = false
    var isHighlighted = false
    /// The page that is left ends after the next one has begun.
    @ObservationIgnored private var reader: UUID?

    fileprivate func begin(_ reader: UUID) {
        if self.reader != reader {
            isHighlighted = false
        }
        self.reader = reader
        isAvailable = false
    }

    fileprivate func found(_ useful: Bool, by reader: UUID) {
        if self.reader == reader {
            isAvailable = useful
            isHighlighted = isHighlighted && useful
        }
    }

    fileprivate func end(_ reader: UUID) {
        if self.reader == reader {
            self.reader = nil
            isAvailable = false
            isHighlighted = false
        }
    }

    /// Everything else on the picture turns pages, zooms and hides the controls.
    static func takesTouch(isHighlighted: Bool, isOnItem: Bool, hasSelection: Bool) -> Bool {
        hasSelection || isHighlighted && isOnItem
    }
}

/// Reads one picture at a time. What was read from an earlier picture never reaches the screen.
@MainActor final class PictureReader<Reading> {
    private let id = UUID()
    private let isSupported: Bool
    private let delay: Duration
    private let read: @MainActor (PlatformImage) async throws -> Reading
    private let isUseful: (Reading) -> Bool
    private let show: @MainActor (Reading?) -> Void
    private weak var liveText: LiveText?
    private weak var picture: PlatformImage?
    private var reading: Task<Void, Never>?

    init(
        isSupported: Bool,
        delay: Duration = .milliseconds(300),
        read: @escaping @MainActor (PlatformImage) async throws -> Reading,
        isUseful: @escaping (Reading) -> Bool,
        show: @escaping @MainActor (Reading?) -> Void
    ) {
        self.isSupported = isSupported
        self.delay = delay
        self.read = read
        self.isUseful = isUseful
        self.show = show
    }

    func follow(_ picture: PlatformImage?, for liveText: LiveText?) {
        guard isSupported, let picture, let liveText else { return stop() }
        guard picture !== self.picture || liveText !== self.liveText else { return }
        reading?.cancel()
        self.picture = picture
        self.liveText = liveText
        show(nil)
        reading = Task {
            liveText.begin(id)
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            let found = try? await read(picture)
            guard !Task.isCancelled else { return }
            let useful = found.flatMap { isUseful($0) ? $0 : nil }
            liveText.found(useful != nil, by: id)
            show(useful)
        }
    }

    func stop() {
        guard let liveText else { return }
        reading?.cancel()
        reading = Task { liveText.end(id) }
        self.liveText = nil
        picture = nil
        show(nil)
    }
}

private extension ImageAnalyzer {
    static var photoContent: AnalysisTypes {
        [.text, .machineReadableCode, .visualLookUp]
    }
}

extension PictureReader where Reading == ImageAnalysis {
    convenience init(show: @escaping @MainActor (ImageAnalysis?) -> Void) {
        let analyzer = ImageAnalyzer()
        self.init(
            isSupported: ImageAnalyzer.isSupported,
            read: { picture in
                #if os(iOS)
                    try await analyzer.analyze(picture, configuration: .init(ImageAnalyzer.photoContent))
                #else
                    try await analyzer.analyze(
                        picture, orientation: .up, configuration: .init(ImageAnalyzer.photoContent)
                    )
                #endif
            },
            isUseful: { $0.hasResults(for: ImageAnalyzer.photoContent) },
            show: show
        )
    }
}
