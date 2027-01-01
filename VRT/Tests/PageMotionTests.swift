import AVFoundation
import Photos
import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor final class PageMotionTests: XCTestCase {
    private var soundChanges: [PlaybackSound.Use] = []
    private var isSlow = false
    private var pending: [@MainActor () -> Void] = []

    func testPhotosMoveTheWayThatApplePhotosShowsThem() {
        XCTAssertEqual(PageMotion(.video, .none), .video)
        XCTAssertEqual(PageMotion(.livePhoto, .none), .live)
        XCTAssertEqual(PageMotion(.videoLooping, .autoloop), .loop)
        XCTAssertEqual(PageMotion(.videoLooping, .mirror), .bounce)
        XCTAssertEqual(PageMotion(.image, .longExposure), .longExposure)
        XCTAssertEqual(PageMotion(.image, .none), .still)
        XCTAssertEqual(PageMotion(.imageAnimated, .none), .still)
    }

    func testOnlyMoviesOfferToPlayAndOnlyLoopsRepeat() {
        let motions: [PageMotion] = [.still, .video, .live, .loop, .bounce, .longExposure]
        XCTAssertEqual(motions.filter(\.isMovie), [.video, .loop, .bounce])
        XCTAssertEqual(motions.filter(\.repeats), [.loop, .bounce])
        XCTAssertEqual(motions.compactMap(\.badge?.title), ["LIVE", "ループ", "バウンス", "長時間露光"])
    }

    func testOnlyApplePhotosAreAskedForTheirEffect() {
        XCTAssertNil(PageMotion(known: media(.apple, .live)))
        XCTAssertEqual(PageMotion(known: media(.apple, .video)), .video)
        XCTAssertEqual(PageMotion(known: media(.immich, .live)), .live)
        XCTAssertEqual(PageMotion(known: media(.immich, .video)), .video)
    }

    func testReadOnlyPhotoIsNeverAskedForItsEffect() async throws {
        let library = try await DatedLibrary([0])
        let photo = media(.apple, .live)
        library.model.fetchMotion = { _, _ in .loop }
        let motion = try await library.model.pageMotion(photo)
        XCTAssertEqual(motion, .loop)
        try library.makeReadOnly(0)
        library.model.fetchMotion = { _, _ in
            XCTFail("The photo must not be read")
            return .loop
        }
        do {
            _ = try await library.model.pageMotion(photo)
            XCTFail("The effect must not be used")
        } catch {}
    }

    func testLivePhotoMovesWhileItIsHeld() async throws {
        let playback = try await following()
        playback.press(true)
        try await eventually { playback.phase == .ready }
        let live = try XCTUnwrap(playback.live(on: 1))
        XCTAssertTrue(live.isPlaying)
        XCTAssertNil(playback.live(on: 2))
        playback.press(false)
        XCTAssertFalse(live.isPlaying)
        XCTAssertEqual(soundChanges, [.audible, .none])
        playback.press(true)
        XCTAssertTrue(playback.live(on: 1) === live, "The Live Photo is read only once")
        XCTAssertTrue(live.isPlaying)
    }

    func testLivePhotoMovesOnlyWhenItMixesWithOtherSounds() async throws {
        isSlow = true
        let playback = try await following()
        playback.press(true)
        try await eventually { playback.phase == .ready }
        let live = try XCTUnwrap(playback.live(on: 1))
        XCTAssertFalse(live.isPlaying)
        pending.removeFirst()()
        XCTAssertTrue(live.isPlaying)
        playback.press(false)
        playback.press(true)
        playback.press(false)
        pending.forEach { $0() }
        XCTAssertFalse(live.isPlaying, "It was released before it could start")
    }

    func testLivePhotoThatArrivesAfterTheReleaseStaysStill() async throws {
        let held = Held()
        let playback = try await following { await held.wait() }
        playback.press(true)
        try await eventually { held.isWaiting }
        playback.press(false)
        held.release()
        try await eventually { playback.phase == .ready }
        XCTAssertEqual(playback.live(on: 1)?.isPlaying, false)
        XCTAssertEqual(soundChanges, [])
    }

    func testTurningThePageEndsTheLivePhoto() async throws {
        let playback = try await following()
        playback.press(true)
        try await eventually { playback.phase == .ready }
        let live = try XCTUnwrap(playback.live(on: 1))
        playback.follow(nil)
        XCTAssertFalse(live.isPlaying)
        XCTAssertNil(playback.live(on: 1))
        XCTAssertNil(playback.motion)
        XCTAssertEqual(soundChanges, [.audible, .none])
    }

    func testGoingToTheBackgroundEndsTheLivePhoto() async throws {
        let playback = try await following()
        playback.press(true)
        try await eventually { playback.phase == .ready }
        playback.pause()
        XCTAssertEqual(playback.live(on: 1)?.isPlaying, false)
    }

    func testHoldingAnythingButALivePhotoReadsNothing() async throws {
        let playback = try await following(.longExposure) { XCTFail("Nothing moves") }
        playback.press(true)
        XCTAssertEqual(playback.phase, .idle)
    }

    func testEffectThatIsKnownAfterThePageWasLeftIsIgnored() async throws {
        let held = Held()
        let describe: PagePlayback.Describe = { media in
            guard media.photo == 1 else { return .video }
            await held.wait()
            return .loop
        }
        let playback = PagePlayback(sound: sound(), describe: describe) { _, _ in throw CancellationError() }
        playback.follow(media(.apple, .live))
        try await eventually { held.isWaiting }
        playback.follow(media(.apple, .video, photo: 2))
        try await eventually { playback.motion == .video }
        held.release()
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(playback.motion, .video)
    }

    func testLoopRepeatsFromTheStart() async throws {
        let url = try PrivateVideoFixture.mediaURL(container: "mov")
        let playback = PagePlayback(sound: sound(), describe: { _ in .loop }, load: { _, _ in
            PageMovie(
                content: .movie(AVPlayerItem(url: url), repeats: true),
                isPermitted: { true },
                isCurrent: { true }
            )
        })
        playback.follow(media(.apple, .live))
        playback.play()
        try await eventually { playback.phase == .ready }
        XCTAssertEqual(playback.player(on: 1)?.repeats, true)
        playback.stop()
    }

    private func following(
        _ motion: PageMotion = .live, read: @escaping @MainActor () async -> Void = {}
    ) async throws -> PagePlayback {
        let playback = PagePlayback(sound: sound(), describe: { _ in motion }, load: { _, _ in
            await read()
            return try PageMovie(content: .live(Self.livePhoto()), isPermitted: { true }, isCurrent: { true })
        })
        playback.follow(media(.apple, .live))
        try await eventually { playback.motion == motion }
        return playback
    }

    /// PhotoKit makes real ones only from its library or from files. These tests never draw it.
    private static func livePhoto() throws -> PHLivePhoto {
        let type: NSObject.Type = PHLivePhoto.self
        return try XCTUnwrap(type.init() as? PHLivePhoto)
    }

    private func sound() -> PlaybackSound {
        PlaybackSound(othersArePlaying: { false }, apply: { use, mixes in
            self.soundChanges.append(use)
            if self.isSlow {
                self.pending.append(mixes)
            } else {
                mixes()
            }
        })
    }

    private func media(_ provider: Provider, _ kind: PlaybackKind, photo: Int64 = 1) -> PageMedia {
        let key = AssetKey(provider: provider, scope: "test", assetID: "photo-0")
        return PageMedia(photo: photo, key: key, members: [key], identifier: "1", kind: kind)
    }
}
