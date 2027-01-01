import SuwopShell

extension InsightWorker.Job {
    /// The lookup is open only while a pass runs, and only the button of the user begins the first one.
    static func places(
        lookup: PlaceNameLookup = .apple(),
        confirm: @escaping @MainActor (StoredAsset) async throws -> Void
    ) -> Self {
        InsightWorker.Job(
            kinds: [.place],
            version: 1,
            texts: .init(
                working: "撮影地の名前を調べています…",
                finished: "撮影地の名前から検索できます。",
                stopped: "停止しました。調べた名前は保持しています。",
                unreachable: "名前を取得できない写真が残っています。しばらくしてから再開してください。"
            ),
            setting: nil,
            source: library,
            begin: { await lookup.start() },
            end: { await lookup.stop() },
            find: { _, asset in
                do {
                    try await confirm(asset)
                    guard let latitude = asset.latitude, let longitude = asset.longitude,
                          let cell = PlaceCell(latitude: latitude, longitude: longitude)
                    else { return .found([.place(.init(place: PlaceName()))]) }
                    // The turn may come minutes later, so the photo is confirmed again before anything is sent.
                    let found = try await lookup.name(of: cell) { try await confirm(asset) }
                    return .found([.place(.init(place: PlaceName(found)))])
                } catch PlaceNameError.limited, PlaceNameError.unavailable, PreviewLoadError.missingConnection {
                    return .unreachable
                }
            }
        )
    }
}

private extension PlaceName {
    init(_ place: MapPlace?) {
        self.init(
            city: place?.city,
            country: place?.country,
            district: place?.district,
            name: place?.water,
            state: place?.administrativeArea
        )
    }
}
