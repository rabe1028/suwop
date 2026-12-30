import Foundation
@testable import SuwopShell
import Testing

struct SelectionSweepTests {
    private final class Library {
        var selected: Set<Int64>
        var shown: Set<Int64>?
        let count: Int

        init(count: Int, selected: Set<Int64> = []) {
            self.count = count
            self.selected = selected
        }

        func move(_ sweep: inout SelectionSweep, to end: Int) {
            let changes = sweep.move(
                to: end,
                tile: { self.count > $0 ? photo(Int64($0)) : nil },
                isSelected: { (self.shown ?? self.selected).contains($0.id) }
            )
            for change in changes {
                let ids = change.tiles.map(\.id)
                selected = change.selected ? selected.union(ids) : selected.subtracting(ids)
            }
        }
    }

    @Test func coversEveryPhotoBetweenTheFirstAndTheFinger() {
        let library = Library(count: 20)
        var sweep = SelectionSweep(start: 4, selects: true)
        library.move(&sweep, to: 4)
        library.move(&sweep, to: 9)
        #expect(library.selected == Set(4 ... 9))
    }

    @Test func returningGivesPhotosTheirEarlierState() {
        let library = Library(count: 20, selected: [7])
        var sweep = SelectionSweep(start: 4, selects: true)
        library.move(&sweep, to: 10)
        #expect(library.selected == Set(4 ... 10))
        library.move(&sweep, to: 5)
        #expect(library.selected == [4, 5, 7])
        library.move(&sweep, to: 2)
        #expect(library.selected == [2, 3, 4, 7])
    }

    @Test func startingOnASelectedPhotoClearsTheOthers() {
        let library = Library(count: 20, selected: Set(0 ... 9))
        var sweep = SelectionSweep(start: 3, selects: false)
        library.move(&sweep, to: 6)
        #expect(library.selected == [0, 1, 2, 7, 8, 9])
        library.move(&sweep, to: 3)
        #expect(library.selected == [0, 1, 2, 4, 5, 6, 7, 8, 9])
    }

    @Test func aLateAnswerOfTheLibraryDoesNotChangeWhatWasSelected() {
        let library = Library(count: 20, selected: [7])
        let before = library.selected
        var sweep = SelectionSweep(start: 4, selects: true)
        library.move(&sweep, to: 9)
        library.move(&sweep, to: 5)
        library.shown = library.selected.union(6 ... 9)
        library.move(&sweep, to: 9)
        #expect(library.selected == before.union(4 ... 9))
        library.move(&sweep, to: 4)
        #expect(library.selected == before.union([4]))
    }

    @Test func eachCopyOfAPhotoKeepsItsOwnState() {
        let copies = ["first", "second"].map { name in
            var copy = photo(7)
            copy.candidate = AssetKey(provider: .apple, scope: "apple", assetID: name)
            return copy
        }
        var selected: Set = ["second"]
        var sweep = SelectionSweep(start: 0, selects: true)
        for end in [0, 1, 0] {
            let changes = sweep.move(to: end, tile: { copies[$0] }, isSelected: {
                selected.contains($0.candidate?.assetID ?? "")
            })
            for change in changes {
                let names = change.tiles.compactMap(\.candidate?.assetID)
                selected = change.selected ? selected.union(names) : selected.subtracting(names)
            }
        }
        #expect(selected == ["first", "second"])
    }

    @Test func placesWithoutAPhotoAreSkipped() {
        let library = Library(count: 6)
        var sweep = SelectionSweep(start: 4, selects: true)
        library.move(&sweep, to: 11)
        #expect(library.selected == [4, 5])
    }
}

func photo(
    _ id: Int64,
    instant: Double? = nil,
    badges: Int64 = 0,
    playback: PlaybackKind? = nil,
    presence: Presence = .appleOnly
) -> PhotoTile {
    PhotoTile(
        badges: badges,
        cursor: Cursor(id: id, instant: instant),
        id: id,
        memberCount: 1,
        playback: playback,
        presence: presence,
        preview: PreviewRef(
            cacheId: String(id),
            key: AssetKey(provider: .apple, scope: "apple", assetID: String(id)),
            revision: "1"
        ),
        selected: false
    )
}

struct SpokenTitleTests {
    @Test func namesKindDateFavoriteAndPlaces() {
        let instant = 1_780_270_200.0
        let date = Date(timeIntervalSince1970: instant).formatted(date: .long, time: .shortened)
        #expect(photo(1, instant: instant).spokenTitle == "写真、\(date)、Apple のみ")
        #expect(photo(1, instant: instant).spokenTitle(orderedBy: .addedOldest) == "写真、追加日 \(date)、Apple のみ")
        #expect(photo(1, badges: 1, playback: .video, presence: .both).spokenTitle
            == "ビデオ、お気に入り、Apple・Immichに原本あり")
        #expect(photo(1, badges: 8).spokenTitle == "RAW 写真、Apple のみ")
        #expect(photo(1, playback: .live).spokenTitle == "Live Photo、Apple のみ")
    }
}
