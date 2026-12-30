import AVFoundation
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PagePlaybackTests: XCTestCase {
    private var permitted = true
    private var current = true
    private var discarded = 0
    private var isUnreadable = false
    private var soundChanges: [PlaybackSound.Use] = []

    func testNothingIsReadBeforeSomeoneAsksToPlay() async throws {
        var reads = 0
        let playback = playback { _, _ in
            reads += 1
            return try self.movie()
        }
        playback.play()
        playback.follow(media(1))
        XCTAssertEqual(playback.phase, .idle)
        XCTAssertEqual(reads, 0)
        playback.play()
        playback.play()
        try await eventually { playback.phase == .ready }
        XCTAssertEqual(reads, 1)
        XCTAssertEqual(playback.player(on: 1)?.isPlaying, true)
    }

    func testTurningThePageStopsTheMovieAndReleasesIt() async throws {
        let playback = try await playing(1)
        let player = try XCTUnwrap(playback.player(on: 1))
        playback.follow(media(2))
        XCTAssertNil(playback.player(on: 1))
        XCTAssertNil(playback.player(on: 2))
        XCTAssertFalse(player.isPlaying)
        XCTAssertNil(player.player.currentItem)
        XCTAssertEqual(playback.phase, .idle)
        XCTAssertEqual(discarded, 1)
        XCTAssertEqual(soundChanges, [.audible, .none])
    }

    func testMovieIsOnlyOnItsOwnPage() async throws {
        let playback = try await playing(1)
        XCTAssertNil(playback.player(on: 2))
        playback.follow(media(1))
        XCTAssertNotNil(playback.player(on: 1), "The same photo keeps playing")
    }

    func testAnotherVersionOfThePhotoStopsTheMovie() async throws {
        let playback = try await playing(1)
        playback.follow(media(1, identifier: "edited"))
        XCTAssertNil(playback.player(on: 1))
        XCTAssertEqual(discarded, 1)
    }

    func testMovieThatArrivesAfterThePageWasLeftIsDiscarded() async throws {
        let held = Held()
        let playback = playback { media, _ in
            if media.photo == 1 {
                await held.wait()
            }
            return try self.movie()
        }
        playback.follow(media(1))
        playback.play()
        try await eventually { held.isWaiting }
        playback.follow(media(2))
        playback.play()
        try await eventually { playback.phase == .ready }
        let second = playback.player(on: 2)
        held.release()
        try await eventually { self.discarded == 1 }
        XCTAssertNotNil(second)
        XCTAssertTrue(playback.player(on: 2) === second)
        XCTAssertEqual(playback.phase, .ready)
    }

    func testCancelledReadLeavesThePictureAlone() async throws {
        let held = Held()
        let playback = playback { _, progress in
            progress(0.5)
            await held.wait()
            progress(0.9)
            return try self.movie()
        }
        playback.follow(media(1))
        playback.play()
        try await eventually { playback.phase == .loading(0.5) }
        playback.stop()
        held.release()
        try await eventually { self.discarded == 1 }
        XCTAssertEqual(playback.phase, .idle)
        XCTAssertNil(playback.player(on: 1))
    }

    func testMovieDoesNotStartOnceTheAppWentAwayWhileItWasRead() async throws {
        let held = Held()
        let playback = playback { _, _ in
            await held.wait()
            return try self.movie()
        }
        playback.follow(media(1))
        playback.play()
        try await eventually { held.isWaiting }
        playback.pause()
        held.release()
        try await eventually { self.discarded == 1 || playback.phase == .ready }
        XCTAssertNil(playback.player(on: 1))
        XCTAssertEqual(playback.phase, .idle)
        XCTAssertEqual(soundChanges, [])
    }

    func testPausedMovieStaysOnItsPage() async throws {
        let playback = try await playing(1)
        playback.pause()
        XCTAssertEqual(playback.player(on: 1)?.isPlaying, false)
        XCTAssertEqual(playback.phase, .ready)
        XCTAssertEqual(discarded, 0)
    }

    func testMovieIsRefusedWhenTheAccessChangedWhileItWasRead() async throws {
        let playback = playback { _, _ in
            self.permitted = false
            return try self.movie()
        }
        playback.follow(media(1))
        playback.play()
        try await eventually { self.discarded == 1 }
        XCTAssertNil(playback.player(on: 1))
        guard case .failed = playback.phase else { return XCTFail("The refusal must be explained") }
    }

    func testNativeChangeStopsOnlyAMovieThatIsNoLongerPermitted() async throws {
        let playback = try await playing(1)
        playback.withdraw()
        XCTAssertNotNil(playback.player(on: 1))
        permitted = false
        playback.withdraw()
        XCTAssertNil(playback.player(on: 1))
        XCTAssertEqual(discarded, 1)
    }

    func testCatalogChangeStopsAMovieWithoutAccess() async throws {
        let playback = try await playing(1)
        await playback.recheck()
        XCTAssertNotNil(playback.player(on: 1))
        current = false
        await playback.recheck()
        XCTAssertNil(playback.player(on: 1))
    }

    func testFailedReadCanBeRepeated() async throws {
        isUnreadable = true
        let playback = playback { _, _ in
            if self.isUnreadable {
                throw SuwopError("Unreadable")
            }
            return try self.movie()
        }
        playback.follow(media(1))
        playback.play()
        try await eventually { playback.phase == .failed("Unreadable") }
        isUnreadable = false
        playback.play()
        try await eventually { playback.phase == .ready }
    }

    func testUnplayableMovieIsReported() async throws {
        let broken = FixtureCatalog.directory().appendingPathComponent("broken.mov")
        try FileManager.default.createDirectory(
            at: broken.deletingLastPathComponent(), withIntermediateDirectories: true
        )
        try Data("broken".utf8).write(to: broken)
        let playback = playback { _, _ in try self.movie(AVPlayerItem(url: broken)) }
        playback.follow(media(1))
        playback.play()
        try await eventually {
            if case .failed = playback.phase {
                return true
            }
            return false
        }
        XCTAssertNil(playback.player(on: 1))
        XCTAssertEqual(discarded, 1)
    }

    private func playing(_ photo: Int64) async throws -> PagePlayback {
        let playback = playback { _, _ in try self.movie() }
        playback.follow(media(photo))
        playback.play()
        try await eventually { playback.phase == .ready }
        return playback
    }

    private func playback(_ load: @escaping PagePlayback.Load) -> PagePlayback {
        PagePlayback(
            sound: PlaybackSound(othersArePlaying: { false }, apply: { use, mixes in
                self.soundChanges.append(use)
                mixes()
            }),
            describe: { _ in .video },
            load: load
        )
    }

    private func movie(_ item: AVPlayerItem? = nil) throws -> PageMovie {
        try PageMovie(
            content: .movie(
                item ?? AVPlayerItem(url: PrivateVideoFixture.mediaURL(container: "mov")), repeats: false
            ),
            isPermitted: { self.permitted },
            isCurrent: { self.current },
            discard: { self.discarded += 1 }
        )
    }

    private func media(_ photo: Int64, identifier: String = "1") -> PageMedia {
        let key = DatedLibrary.key(Int(photo))
        return PageMedia(photo: photo, key: key, members: [key], identifier: identifier, kind: .video)
    }
}

@MainActor final class PageMovieAccessTests: XCTestCase {
    func testMovieIsPermittedUntilTheAccessChanges() async throws {
        let library = try await DatedLibrary([0])
        let movie = try await library.model.pageMovie(media, progress: { _ in }, from: read)
        XCTAssertTrue(movie.isPermitted())
        var isCurrent = await movie.isCurrent()
        XCTAssertTrue(isCurrent)
        library.model.invalidateThumbnails()
        XCTAssertFalse(movie.isPermitted())
        isCurrent = await movie.isCurrent()
        XCTAssertFalse(isCurrent)
    }

    func testMovieOfARemovedPhotoIsNoLongerCurrent() async throws {
        let library = try await DatedLibrary([0, 1])
        let movie = try await library.model.pageMovie(media, progress: { _ in }, from: read)
        try await library.contain([1])
        let isCurrent = await movie.isCurrent()
        XCTAssertFalse(isCurrent)
    }

    func testMovieStopsBeingPermittedOnceThePhotoIsReadOnly() async throws {
        let library = try await DatedLibrary([0])
        let movie = try await library.model.pageMovie(media, progress: { _ in }, from: read)
        try library.makeReadOnly(0)
        XCTAssertFalse(movie.isPermitted())
    }

    func testReadOnlyAndRemovedPhotosAreNeverRead() async throws {
        let library = try await DatedLibrary([0, 1])
        try library.makeReadOnly(0)
        let refuse: LibraryModel.MovieSource = { _, _, _ in
            XCTFail("The movie must not be read")
            throw CancellationError()
        }
        await assertRefused { try await library.model.pageMovie(self.media, progress: { _ in }, from: refuse) }
        let other = try await DatedLibrary([1])
        await assertRefused { try await other.model.pageMovie(self.media, progress: { _ in }, from: refuse) }
    }

    func testMovieIsRefusedWhenThePhotoLeavesWhileItIsRead() async throws {
        let library = try await DatedLibrary([0, 1])
        var discarded = 0
        let source = PageSource(content: Self.content, discard: { discarded += 1 })
        await assertRefused {
            try await library.model.pageMovie(self.media, progress: { _ in }, from: { _, _, _ in
                try await library.contain([1])
                return source
            })
        }
        XCTAssertEqual(discarded, 1)
    }

    func testMovieFromAnotherCopyStopsOnceThatCopyIsReadOnly() async throws {
        let library = try await DatedLibrary([0, 1])
        let movie = try await library.model.pageMovie(media, progress: { _ in }, from: { _, _, _ in
            PageSource(content: Self.content, keys: [DatedLibrary.key(1)])
        })
        XCTAssertTrue(movie.isPermitted())
        try library.makeReadOnly(1)
        XCTAssertFalse(movie.isPermitted())
    }

    private static var content: PageContent {
        .movie(AVPlayerItem(asset: AVMutableComposition()), repeats: false)
    }

    private let media = PageMedia(
        photo: 1, key: DatedLibrary.key(0), members: [DatedLibrary.key(0)], identifier: "1", kind: .video
    )
    private let read: LibraryModel.MovieSource = { _, _, _ in PageSource(content: PageMovieAccessTests.content) }

    private func assertRefused(_ read: () async throws -> PageMovie, line: UInt = #line) async {
        do {
            _ = try await read()
            XCTFail("The movie must not be used", line: line)
        } catch {}
    }
}

@MainActor final class Held {
    private var waiting: CheckedContinuation<Void, Never>?

    var isWaiting: Bool {
        waiting != nil
    }

    func wait() async {
        await withCheckedContinuation { waiting = $0 }
    }

    func release() {
        waiting?.resume()
        waiting = nil
    }
}
