import Foundation
import SuwopShell
import Testing

@Test func fingerprintConsumesChunksWithoutAnExportAndIgnoresLateCallbacks() async throws {
    let gate = try FingerprintRequest { _ in Issue.record("Unexpected cancellation") }
    gate.receivedData(Data("a".utf8))
    gate.receivedData(Data())
    gate.receivedData(Data("bc".utf8))
    gate.completed(nil)
    gate.receivedData(Data("ignored".utf8))
    gate.completed(CancellationError())
    let result = try await withCheckedThrowingContinuation { gate.install($0) }
    #expect(result.bytes == 3)
    #expect(result.sha1 == "a9993e364706816aba3e25717850c26c9cd0d89d")
}

@Test func fingerprintCancellationStopsALateRequestAndRejectsPartialData() async throws {
    let cancellations = AsyncStream<Int32>.makeStream()
    let gate = try FingerprintRequest { cancellations.continuation.yield($0) }
    gate.receivedData(Data([1]))
    gate.cancel()
    gate.setRequest(41)
    gate.completed(nil)
    cancellations.continuation.finish()
    var iterator = cancellations.stream.makeAsyncIterator()
    #expect(await iterator.next() == 41)
    await #expect(throws: CancellationError.self) {
        try await withCheckedThrowingContinuation { gate.install($0) }
    }
}

@Test func fingerprintRejectsEmptyOrUnavailableOriginal() async throws {
    for failure in [false, true] {
        let gate = try FingerprintRequest { _ in }
        if failure {
            gate.receivedData(Data([1]))
        }
        gate.completed(failure ? CancellationError() : nil)
        await #expect(throws: (any Error).self) {
            try await withCheckedThrowingContinuation { gate.install($0) }
        }
    }
}
