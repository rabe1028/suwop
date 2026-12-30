import AVFoundation
@testable import SuwopVRTHost
import XCTest

@MainActor final class MoviePlayerTests: XCTestCase {
    private var soundChanges: [PlaybackSound.Use] = []
    private var othersArePlaying = false
    private var isSlow = false
    private var pending: [@MainActor () -> Void] = []

    func testMovieStopsAtItsEndAndStartsOver() async throws {
        let player = try player()
        try await eventually { player.duration > 0 }
        player.play()
        player.seek(to: player.duration - 0.2)
        try await eventually { !player.isPlaying }
        XCTAssertTrue(player.isAtEnd)
        XCTAssertEqual(soundChanges, [.audible, .none])
        player.play()
        XCTAssertFalse(player.isAtEnd)
        XCTAssertTrue(player.isPlaying)
        player.release()
        XCTAssertEqual(soundChanges, [.audible, .none, .audible, .none])
    }

    func testRepeatedMovieGoesOn() async throws {
        let player = try player()
        try await eventually { player.duration > 0 }
        player.repeats = true
        player.play()
        player.seek(to: player.duration - 0.2)
        try await eventually { player.time < player.duration / 2 }
        XCTAssertTrue(player.isPlaying)
        player.release()
    }

    func testMovieIsSilentWhileOtherSoundsPlay() throws {
        othersArePlaying = true
        let player = try player()
        XCTAssertTrue(player.isMuted)
        XCTAssertTrue(player.player.isMuted)
        XCTAssertEqual(soundChanges, [])
        player.play()
        XCTAssertEqual(soundChanges, [.silent])
        player.isMuted = false
        XCTAssertEqual(soundChanges, [.silent, .audible])
        XCTAssertFalse(player.player.isMuted)
        player.isMuted = true
        XCTAssertTrue(player.player.isMuted)
        XCTAssertEqual(soundChanges, [.silent, .audible], "The movie goes on without its sound")
        player.release()
        XCTAssertEqual(soundChanges, [.silent, .audible, .none])
    }

    func testSoundOfAPausedMovieChangesNothing() throws {
        let player = try player()
        player.isMuted = true
        player.isMuted = false
        XCTAssertEqual(soundChanges, [])
        player.release()
        XCTAssertEqual(soundChanges, [])
    }

    func testMovieStartsOnlyWhenItMixesWithOtherSounds() async throws {
        (othersArePlaying, isSlow) = (true, true)
        let player = try player()
        try await eventually { player.duration > 0 }
        player.play()
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(player.player.rate, 0)
        XCTAssertTrue(player.isPlaying)
        settle()
        XCTAssertEqual(player.player.rate, 1)
        player.release()
    }

    func testMoviePausedBeforeItMixesStaysStill() throws {
        isSlow = true
        let player = try player()
        player.play()
        player.pause()
        settle()
        XCTAssertEqual(player.player.rate, 0)
        XCTAssertEqual(soundChanges, [.audible, .none])
    }

    func testMovieStartedAgainWaitsForTheLastChange() throws {
        isSlow = true
        let player = try player()
        player.play()
        player.pause()
        player.play()
        pending.removeFirst()()
        XCTAssertEqual(player.player.rate, 0, "The sound of the first start was already given back")
        settle()
        XCTAssertEqual(player.player.rate, 1)
        player.release()
    }

    func testScrubbingHoldsTheMovieAndGoesOnAfterwards() async throws {
        let player = try player()
        try await eventually { player.duration > 0 }
        player.play()
        player.scrub(true)
        player.seek(to: player.duration / 2)
        XCTAssertEqual(player.player.rate, 0)
        XCTAssertEqual(player.time, player.duration / 2)
        player.scrub(false)
        XCTAssertTrue(player.isPlaying)
        player.scrub(true)
        player.seek(to: player.duration + 10)
        XCTAssertEqual(player.time, player.duration)
        player.scrub(false)
        XCTAssertFalse(player.isPlaying, "Nothing is left to play")
        player.release()
    }

    func testMovieThatTheSystemPausesIsShownAsPaused() async throws {
        let player = try player()
        try await eventually { player.duration > 0 }
        player.play()
        try await eventually { player.player.timeControlStatus == .playing }
        player.player.pause()
        try await eventually { !player.isPlaying }
        XCTAssertEqual(soundChanges, [.audible, .none])
        player.release()
    }

    func testSoundIsRestoredAfterTheLastMovie() {
        let sound = sound()
        let (first, second) = (UUID(), UUID())
        sound.release(first)
        XCTAssertEqual(soundChanges, [])
        sound.hold(first, muted: false) {}
        sound.hold(second, muted: true) {}
        sound.release(first)
        XCTAssertEqual(soundChanges, [.audible])
        sound.release(second)
        XCTAssertEqual(soundChanges, [.audible, .none])
    }

    private func player() throws -> MoviePlayer {
        let url = try PrivateVideoFixture.mediaURL(container: "mov")
        return MoviePlayer(AVPlayerItem(url: url), sound: sound()) { XCTFail("The movie must play") }
    }

    private func sound() -> PlaybackSound {
        PlaybackSound(othersArePlaying: { self.othersArePlaying }, apply: { use, mixes in
            self.soundChanges.append(use)
            if self.isSlow {
                self.pending.append(mixes)
            } else {
                mixes()
            }
        })
    }

    private func settle() {
        let changes = pending
        pending = []
        changes.forEach { $0() }
    }
}
