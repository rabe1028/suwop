import AVFoundation
@testable import SuwopVRTHost
import XCTest

@MainActor final class MoviePlayerTests: XCTestCase {
    private var soundChanges: [Bool] = []
    private var othersArePlaying = false

    func testMovieStopsAtItsEndAndStartsOver() async throws {
        let player = try player()
        try await eventually { player.duration > 0 }
        player.play()
        player.seek(to: player.duration - 0.2)
        try await eventually { !player.isPlaying }
        XCTAssertTrue(player.isAtEnd)
        XCTAssertEqual(soundChanges, [true, false])
        player.play()
        XCTAssertFalse(player.isAtEnd)
        XCTAssertTrue(player.isPlaying)
        player.release()
        XCTAssertEqual(soundChanges, [true, false, true, false])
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
        player.play()
        XCTAssertEqual(soundChanges, [])
        player.isMuted = false
        XCTAssertEqual(soundChanges, [true])
        XCTAssertFalse(player.player.isMuted)
        player.isMuted = true
        XCTAssertEqual(soundChanges, [true, false])
        player.release()
        XCTAssertEqual(soundChanges, [true, false])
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
        XCTAssertEqual(soundChanges, [true, false])
        player.release()
    }

    func testSoundIsRestoredAfterTheLastMovie() {
        let sound = sound()
        let (first, second) = (UUID(), UUID())
        sound.hold(first, false)
        XCTAssertEqual(soundChanges, [])
        sound.hold(first, true)
        sound.hold(second, true)
        sound.hold(first, false)
        XCTAssertEqual(soundChanges, [true])
        sound.hold(second, false)
        XCTAssertEqual(soundChanges, [true, false])
    }

    private func player() throws -> MoviePlayer {
        let url = try PrivateVideoFixture.mediaURL(container: "mov")
        return MoviePlayer(AVPlayerItem(url: url), sound: sound()) { XCTFail("The movie must play") }
    }

    private func sound() -> PlaybackSound {
        PlaybackSound(othersArePlaying: { self.othersArePlaying }, activate: { self.soundChanges.append($0) })
    }
}
