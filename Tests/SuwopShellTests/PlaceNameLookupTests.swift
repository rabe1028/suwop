import Foundation
import os
@testable import SuwopShell
import Testing

private final class Atlas: Sendable {
    private struct State {
        var time: Duration = .zero
        var asked: [PlaceCell] = []
        var times: [Duration] = []
        var refusals = 0
    }

    private let state: OSAllocatedUnfairLock<State>

    init(refusals: Int = 0) {
        state = OSAllocatedUnfairLock(initialState: State(refusals: refusals))
    }

    var asked: [PlaceCell] {
        state.withLock { $0.asked }
    }

    var times: [Duration] {
        state.withLock { $0.times }
    }

    var clock: PlaceClock {
        PlaceClock(now: { self.state.withLock { $0.time } }, sleep: { wait in
            try Task.checkCancellation()
            self.state.withLock { $0.time += wait }
        })
    }

    func find(_ cell: PlaceCell) throws -> MapPlace? {
        let refused = state.withLock { state in
            state.asked.append(cell)
            state.times.append(state.time)
            state.refusals -= 1
            return state.refusals >= 0
        }
        if refused {
            throw PlaceNameLookup.Refused()
        }
        return MapPlace(city: "\(asked.count)")
    }
}

private struct Offline: Error {}

struct PlaceNameLookupTests {
    private let pace = PlacePace(
        interval: .seconds(2),
        firstPause: .seconds(60),
        longestPause: .seconds(200),
        attempts: 2
    )

    private func lookup(_ atlas: Atlas, remembered: Int = 10) -> PlaceNameLookup {
        PlaceNameLookup(pace: pace, clock: atlas.clock, remembered: remembered) { try atlas.find($0) }
    }

    private func cell(_ latitude: Double, _ longitude: Double = 139) throws -> PlaceCell {
        try #require(PlaceCell(latitude: latitude, longitude: longitude))
    }

    @Test func nothingIsAskedUntilTheUserStarts() async throws {
        let atlas = Atlas()
        let names = lookup(atlas)
        let place = try cell(35)
        await #expect(throws: PlaceNameError.notStarted) { try await names.name(of: place) }
        #expect(atlas.asked.isEmpty)
        await names.start()
        _ = try await names.name(of: place)
        #expect(atlas.asked == [place])
        await names.stop()
        await #expect(throws: PlaceNameError.notStarted) { try await names.name(of: place) }
        #expect(atlas.asked == [place])
    }

    @Test func nearbyPhotosShareOneRequest() async throws {
        let atlas = Atlas()
        let names = lookup(atlas)
        await names.start()
        let first = try await names.name(of: cell(35.0001, 139.0001))
        let second = try await names.name(of: cell(34.9999, 138.9999))
        let far = try await names.name(of: cell(35.01, 139))
        #expect(first == second)
        #expect(first != far)
        #expect(atlas.asked.count == 2)
    }

    @Test func onlyTheCenterOfTheAreaIsSent() throws {
        let sent = try cell(35.65858, 139.74543)
        #expect(sent.latitude == 35.66)
        #expect(sent.longitude == 139.745)
        #expect(try cell(0, 180) == cell(0, -180))
    }

    @Test(arguments: [(91.0, 0.0), (0.0, 181.0), (.nan, 0.0), (0.0, .infinity)])
    func impossibleCoordinatesHaveNoArea(latitude: Double, longitude: Double) {
        #expect(PlaceCell(latitude: latitude, longitude: longitude) == nil)
    }

    @Test func requestsKeepTheirDistance() async throws {
        let atlas = Atlas()
        let names = lookup(atlas)
        await names.start()
        for latitude in [35.0, 36, 37] {
            _ = try await names.name(of: cell(latitude))
        }
        #expect(atlas.times == [.zero, .seconds(2), .seconds(4)])
    }

    @Test func aRefusalPausesAndThenTriesAgain() async throws {
        let atlas = Atlas(refusals: 1)
        let names = lookup(atlas)
        await names.start()
        #expect(try await names.name(of: cell(35)) != nil)
        #expect(atlas.times == [.zero, .seconds(60)])
    }

    @Test func repeatedRefusalsPauseLongerUpToTheLimit() async throws {
        let atlas = Atlas(refusals: 4)
        let names = lookup(atlas)
        await names.start()
        let place = try cell(35)
        await #expect(throws: PlaceNameError.limited(retryAfter: .seconds(120))) { try await names.name(of: place) }
        await #expect(throws: PlaceNameError.limited(retryAfter: .seconds(200))) { try await names.name(of: place) }
        #expect(atlas.times == [.zero, .seconds(60), .seconds(180), .seconds(380)])
        _ = try await names.name(of: place)
        #expect(atlas.times.last == .seconds(580))
        #expect(pace.pause(afterRefusals: .max) == .seconds(200))
    }

    @Test func eachRequestIsConfirmedRightBeforeItIsSent() async throws {
        let atlas = Atlas(refusals: 1)
        let names = lookup(atlas)
        await names.start()
        let place = try cell(35)
        await #expect(throws: Offline.self) {
            try await names.name(of: place) {
                if atlas.asked.count == 1 {
                    throw Offline()
                }
            }
        }
        #expect(atlas.times == [.zero])
        _ = try await names.name(of: place)
        #expect(atlas.asked == [place, place])
        _ = try await names.name(of: place) { throw Offline() }
        #expect(atlas.asked.count == 2)
    }

    @Test func aFailedRequestIsNotRememberedAsANamelessPlace() async throws {
        let calls = OSAllocatedUnfairLock(initialState: 0)
        let names = PlaceNameLookup(pace: pace, clock: Atlas().clock) { _ in
            let call = calls.withLock { calls in
                calls += 1
                return calls
            }
            if call == 1 {
                throw Offline()
            }
            return nil
        }
        await names.start()
        let place = try cell(35)
        await #expect(throws: PlaceNameError.unavailable) { try await names.name(of: place) }
        #expect(try await names.name(of: place) == nil)
        #expect(try await names.name(of: place) == nil)
        #expect(calls.withLock { $0 } == 2)
    }

    @Test func theOldestNameIsForgottenFirst() async throws {
        let atlas = Atlas()
        let names = lookup(atlas, remembered: 2)
        await names.start()
        for latitude in [35.0, 36, 37, 37, 36, 35] {
            _ = try await names.name(of: cell(latitude))
        }
        #expect(try atlas.asked == [cell(35), cell(36), cell(37), cell(35)])
    }

    @Test func cancellingEndsThePauseAndAsksNothingMore() async throws {
        let asked = AsyncStream.makeStream(of: Void.self)
        let names = PlaceNameLookup(pace: PlacePace(firstPause: .seconds(600))) { _ in
            asked.continuation.yield()
            throw PlaceNameLookup.Refused()
        }
        await names.start()
        let place = try cell(35)
        let work = Task { try await names.name(of: place) }
        var requests = asked.stream.makeAsyncIterator()
        await requests.next()
        work.cancel()
        await #expect(throws: CancellationError.self) { try await work.value }
    }

    @Test func stoppingCancelsTheRequestInProgress() async throws {
        let asked = AsyncStream.makeStream(of: Void.self)
        let names = PlaceNameLookup { _ in
            asked.continuation.yield()
            try await Task.sleep(for: .seconds(600))
            return nil
        }
        await names.start()
        let place = try cell(35)
        let work = Task { try await names.name(of: place) }
        var requests = asked.stream.makeAsyncIterator()
        await requests.next()
        await names.stop()
        await #expect(throws: CancellationError.self) { try await work.value }
    }
}

struct ApplePlaceTextTests {
    private func japan(_ city: String, _ context: String, _ lines: [String]) -> MapPlace {
        MapPlace(ApplePlaceText(
            countryCode: "JP",
            country: "日本",
            city: city,
            cityInContext: context,
            addressLines: lines
        ))
    }

    @Test func separatesThePartsOfAJapaneseAddress() {
        let kyoto = japan("京都市", "京都府京都市", ["〒600-8216", "京都府京都市下京区", "東塩小路町1"])
        #expect(kyoto == MapPlace(
            countryCode: "JP", country: "日本", administrativeArea: "京都府", city: "京都市", district: "下京区"
        ))
        let tokyo = japan("港区", "東京都港区", ["〒105-0011", "東京都港区", "芝公園4丁目2-8 東京タワー"])
        #expect(tokyo.administrativeArea == "東京都")
        #expect(tokyo.district == "芝公園")
        let village = japan("大野郡白川村", "岐阜県大野郡白川村", ["〒501-5627", "岐阜県大野郡白川村", "荻町796-1"])
        #expect(village.administrativeArea == "岐阜県")
        #expect(village.district == "荻町")
    }

    @Test func aTownMayBeginWithAKanjiNumeral() {
        #expect(japan("港区", "東京都港区", ["東京都港区", "六本木6丁目10-1"]).district == "六本木")
        #expect(japan("港区", "東京都港区", ["東京都港区", "三田２丁目"]).district == "三田")
    }

    @Test func aTownWhoseNameHoldsANumberIsLeftOut() {
        #expect(japan("帯広市", "北海道帯広市", ["北海道帯広市", "西2条南12丁目"]).district == nil)
        #expect(japan("帯広市", "北海道帯広市", ["北海道帯広市"]).district == nil)
    }

    @Test func readsPlacesOutsideJapan() {
        let bridge = MapPlace(ApplePlaceText(
            countryCode: "US",
            country: "アメリカ合衆国",
            city: "サンフランシスコ",
            cityInContext: "サンフランシスコ, CA",
            addressLines: ["Presidio", "サンフランシスコ, CA  94118"]
        ))
        #expect(bridge.administrativeArea == "CA")
        #expect(bridge.district == nil)
        let paris = MapPlace(ApplePlaceText(countryCode: "FR", country: "フランス", city: "パリ", cityInContext: "パリ"))
        #expect(paris == MapPlace(countryCode: "FR", country: "フランス", city: "パリ"))
    }

    @Test func theOpenSeaHasOnlyItsOwnName() {
        #expect(MapPlace(ApplePlaceText(city: "", cityInContext: "北太平洋")) == MapPlace(water: "北太平洋"))
        #expect(MapPlace(ApplePlaceText()).isEmpty)
    }
}
