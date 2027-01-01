import SuwopShell
import SwiftUI

struct LibraryFilterMenu: View {
    let model: LibraryModel
    let destinations: [GalleryStorageChoice]
    let kinds: KindCounts
    @Binding var browse: LibraryBrowse
    @Binding var choosesConditions: Bool

    var body: some View {
        OnDemandMenu(
            title: title,
            symbol: browse.isFiltered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease",
            id: "galleryFilter"
        ) {
            [
                .section([everything] + conditions.states([.favorite, .edited, .withoutAlbum])),
                .section(conditions.kinds),
                .section([
                    conditions.ratings,
                    .menu("保存先", symbol: "externaldrive", storage),
                    .menu("原本の照合状態", symbol: "checkmark.seal", originalMatch),
                    .action("条件を選ぶ…", symbol: "line.3.horizontal.decrease", id: "chooseConditions") {
                        choosesConditions = true
                    },
                ]),
                .section([.toggle("スクリーンショットを隠す", $browse.hidesScreenshots)]),
            ]
        }
    }

    private var conditions: ConditionEntries {
        ConditionEntries(counts: kinds, conditions: $browse.conditions)
    }

    private var everything: MenuEntry {
        .choice("すべて", symbol: "photo.on.rectangle", selected: !browse.isFiltered) { browse = browse.unfiltered }
    }

    private var storage: [MenuEntry] {
        guard !destinations.isEmpty else {
            return [.action("接続設定を開く") { model.showSettings = true }]
        }
        return [.choice("すべての保存先", nil, in: $browse.destination)]
            + destinations.map { .choice($0.title, $0.id, in: $browse.destination) }
    }

    private var originalMatch: [MenuEntry] {
        [.choice("すべての照合状態", nil, in: $browse.originalMatch)]
            + OriginalMatchFilter.allCases.map { .choice($0.title, $0, in: $browse.originalMatch) }
    }

    private var title: String {
        if let selected = destinations.first(where: { $0.id == browse.destination }) {
            return selected.title
        }
        return browse.originalMatch?.title ?? "絞り込み"
    }
}

struct LibraryOptionsMenu: View {
    let model: LibraryModel
    let isAlone: Bool
    @Binding var sort: PhotoSort
    @Binding var sheet: GallerySheet?
    @Binding var confirmsIndexing: Bool
    let startSlideshow: @MainActor () -> Void
    @AppStorage("galleryDensity") private var density = 3
    @AppStorage(PhotoFraming.setting) private var framing = PhotoFraming.square
    @AppStorage("autoIndexApple") private var indexes = true
    @AppStorage("autoIndexCloud") private var downloads = false

    var body: some View {
        #if os(iOS)
            menu { Offer(model) }
        #else
            LibraryFollower(model: model, value: Offer.init) { offer in menu { offer } }
        #endif
    }

    private func menu(_ offer: @escaping @MainActor () -> Offer) -> some View {
        OnDemandMenu(title: "表示と操作", symbol: "ellipsis.circle", id: "galleryOptions", isAlone: isAlone) {
            entries(offer())
        }
    }

    private func entries(_ offer: Offer) -> [MenuEntry] {
        [
            .section([
                .menu(
                    "並べ替え",
                    symbol: "arrow.up.arrow.down",
                    PhotoSort.offered.map { .choice($0.title, $0, in: $sort) }
                ),
                .menu("写真の大きさ", symbol: "square.grid.3x3", [
                    .choice("大きく表示", 2, in: $density),
                    .choice("標準", 3, in: $density),
                    .choice("多く表示", 5, in: $density),
                ]),
                .menu(
                    "写真の収め方",
                    symbol: "aspectratio",
                    PhotoFraming.allCases.map { .choice($0.title, $0, in: $framing) }
                ),
                .action(
                    "スライドショー", symbol: "play.rectangle", id: "startSlideshow", isEnabled: !isAlone, startSlideshow
                ),
            ]),
            .section([
                .action("ファイルを取り込む…", symbol: "square.and.arrow.down", isEnabled: offer.isIdle) { sheet = .importFiles
                },
                .action("一覧を更新", symbol: "arrow.clockwise", isEnabled: offer.isIdle) {
                    model.refresh(requestPermission: true)
                },
                .menu("原本の照合", symbol: "checkmark.seal", originals(offer)),
            ]),
            .section([
                .action("転送履歴・移動確認", symbol: "arrow.left.arrow.right") { model.showTransfers = true },
                .menu("記録と案内", symbol: "clock.arrow.circlepath", id: "recordsMenu", records(offer)),
                .action("接続設定", symbol: "gearshape", isEnabled: offer.isIdle) { model.showSettings = true },
            ]),
        ]
    }
}

private extension LibraryOptionsMenu {
    struct Offer: Equatable {
        let isIdle: Bool
        let sharesIndex: Bool
        let hasUnverified: Bool
        #if os(macOS)
            let canHint: Bool
        #endif

        @MainActor init(_ model: LibraryModel) {
            isIdle = !model.isBusy
            sharesIndex = model.libraryInfo?.appleAccess == .full
            hasUnverified = model.pendingAppleCount > 0
            #if os(macOS)
                canHint = model.libraryInfo?.hintProgress != nil && hasUnverified
            #endif
        }
    }

    func originals(_ offer: Offer) -> [MenuEntry] {
        [
            .section(automatic(offer)),
            .section(manual(offer)),
        ]
    }

    func automatic(_ offer: Offer) -> [MenuEntry] {
        var entries = [MenuEntry.toggle("Appleの原本を自動照合", $indexes), cloud]
        if indexes, offer.hasUnverified, let status = model.automaticIndex.status {
            entries.append(.note(status))
        }
        return entries
    }

    var cloud: MenuEntry {
        #if os(macOS)
            if model.automaticIndex.hintLibrary != nil {
                return .note("指紋の確認モード・iCloudの自動取得は停止中")
            }
            if ScopedCloudLaunch.through != nil {
                return .note("指定範囲の再照合にのみiCloudを使用（今回の起動中）")
            }
        #endif
        return .toggle("自動照合でiCloudからの取得を許可", isEnabled: indexes, $downloads)
    }

    func manual(_ offer: Offer) -> [MenuEntry] {
        var entries: [MenuEntry] = [
            .action("未照合の原本を照合…", isEnabled: offer.isIdle && offer.hasUnverified) { confirmsIndexing = true },
            .action("照合索引を共有…", isEnabled: offer.isIdle && offer.sharesIndex) { sheet = .sharedIndex },
        ]
        #if os(macOS)
            entries.insert(MacHints(model: model).entry(isEnabled: indexes && offer.canHint), at: 0)
        #endif
        return entries
    }

    func records(_ offer: Offer) -> [MenuEntry] {
        [
            .section([
                .action("Apple の削除と復元", symbol: "trash", isEnabled: offer.isIdle) { model.showAppleTrash = true },
                .action("Apple の非表示", symbol: "eye.slash", id: "appleVisibilityHistory") {
                    model.showAppleVisibility = true
                },
            ]),
            .section([
                .action("Immich のゴミ箱", symbol: "trash", isEnabled: offer.isIdle) { model.showTrash = true },
                .action("Immich のアーカイブ", symbol: "archivebox", id: "immichArchiveHistory") { sheet = .immichArchive },
                .action("Immich のロック写真", symbol: "lock.rectangle", id: "immichLockedPhotosHistory") {
                    sheet = .immichLocked
                },
                .action("Live Photo の再生", symbol: "livephoto", id: "ordinaryLivePairHistory") { sheet = .liveReads },
            ]),
            .section([
                .action("保護した写真", symbol: "lock", id: "protectedPhotosHistory") { sheet = .protected },
                .action("取り込みと複製", symbol: "clock") { sheet = .importHistory },
                .action("編集の貼り付け", symbol: "doc.on.clipboard") { model.showEditPasteRecords = true },
            ]),
        ]
    }
}
