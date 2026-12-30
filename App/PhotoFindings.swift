import CoreGraphics
import Foundation
import SuwopShell

/// The analyses that feed the search beside the embeddings. They share the scenes of the embedding worker.
@MainActor final class PhotoFindings {
    let reading: InsightWorker
    let places: InsightWorker

    init(reading: InsightWorker, places: InsightWorker) {
        self.reading = reading
        self.places = places
    }

    static func connected(
        to shell: AppleShell, library: LibraryModel, search: SemanticSearchModel
    ) -> PhotoFindings {
        let show: @MainActor () async -> Void = { [weak library] in await library?.showFindings() }
        return PhotoFindings(
            reading: InsightWorker(
                store: shell.localStore,
                job: .reading { [weak library] asset in
                    try await shell.analysisPicture(asset, immich: library?.connection(for: asset))
                },
                surroundings: .init(waitsForOthers: { [weak search] in search?.busy == true }, show: show)
            ),
            places: InsightWorker(
                store: shell.localStore,
                job: .places { [weak library] asset in
                    try await shell.confirmAnalysis(of: asset, immich: library?.connection(for: asset))
                },
                surroundings: .init(show: show)
            )
        )
    }

    var wantsBackgroundTime: Bool {
        reading.isOn && reading.progress?.pending != 0
    }

    func follow(foreground: Bool, background: Bool) {
        reading.allow(foreground || background)
        // Coordinates are sent only while the user can see and stop it.
        places.allow(foreground)
    }

    func wake() {
        reading.wake()
        places.wake()
    }
}

extension InsightWorker.Job {
    static func library(of asset: StoredAsset) -> String {
        "\(asset.key.provider.rawValue)/\(asset.key.scope)"
    }

    static func reading(
        text: @escaping @Sendable (CGImage) async throws -> InsightOutcome = PhotoInsight.text,
        scene: @escaping @Sendable (CGImage) async throws -> InsightOutcome = PhotoInsight.scene,
        setting: String = "photoReadingEnabled",
        picture: @escaping @MainActor (StoredAsset) async throws -> CGImage
    ) -> Self {
        InsightWorker.Job(
            kinds: [.text, .scene],
            version: 1,
            texts: .init(
                working: "写真を1枚ずつ読み取っています…",
                finished: "読み取った文字と場面から検索できます。",
                stopped: "停止しました。読み取った結果は保持しています。",
                unreachable: "写真を取得できない保存先があります。接続を確認してから再開してください。"
            ),
            setting: setting,
            source: library,
            find: { kind, asset in
                // A photo that still needs its text is read once for both, since loading it costs the most.
                let kinds: [InsightKind] = kind == .text ? [.text, .scene] : [kind]
                let image: CGImage
                do {
                    image = try await picture(asset)
                } catch let error as PreviewLoadError {
                    return error.answer(for: kinds)
                }
                var outcomes: [InsightOutcome] = []
                var failed = false
                for kind in kinds {
                    do {
                        try await outcomes.append(kind == .text ? text(image) : scene(image))
                    } catch {
                        try Task.checkCancellation()
                        failed = true
                        outcomes.append(.failure(error, of: kind))
                    }
                }
                return failed ? .failed(outcomes) : .found(outcomes)
            }
        )
    }
}

private extension InsightOutcome {
    static func failure(_ error: any Error, of kind: InsightKind) -> InsightOutcome {
        .failed(.init(kind: kind, reason: error.userFacingMessage))
    }
}

private extension PreviewLoadError {
    func answer(for kinds: [InsightKind]) -> InsightAnswer {
        switch self {
        case .accessChanged: .skipped
        case .missingConnection, .network, .http(401), .http(403), .http(429), .http(500...): .unreachable
        case .http(404), .invalidImage: .unreadable(kinds.map { .failure(self, of: $0) })
        case .http, .photoLibraryUnavailable: .failed(kinds.map { .failure(self, of: $0) })
        }
    }
}

extension LibraryModel {
    func connection(for asset: StoredAsset) async -> ImmichConnection? {
        // Immich photos need the stored connection and the session refresh establishes.
        await untilSettled()
        return view?.immichConnections.first { $0.scope == asset.key.scope }
    }

    /// Findings are saved without an event, so the screens would keep the earlier answers.
    func showFindings() async {
        guard !isBusy, let snapshot = try? await runtime?.snapshot(), !isBusy,
              snapshot.catalogSeq != catalogSeq else { return }
        publish(snapshot)
    }
}
