import SuwopShell
import Testing

@Test func imageCallbackResolvesOnceAndCanFinishBeforeRequestRegistration() async throws {
    let gate = CallbackGate<Int> { _ in Issue.record("Image completion cancelled the native request") }
    let result = try await withCheckedThrowingContinuation { continuation in
        gate.install(continuation)
        gate.finish(.success(7))
        gate.setRequest(42)
        gate.finish(.failure(CancellationError()))
    }
    #expect(result == 7)
}

@Test func imageCancellationBeforeRequestRegistrationCancelsTheLateRequest() async {
    let cancellations = AsyncStream<Int32>.makeStream()
    let gate = CallbackGate<Int> { cancellations.continuation.yield($0) }
    gate.cancel()
    gate.setRequest(42)
    await #expect(throws: CancellationError.self) {
        _ = try await withCheckedThrowingContinuation { gate.install($0) }
    }
    cancellations.continuation.finish()
    var iterator = cancellations.stream.makeAsyncIterator()
    #expect(await iterator.next() == 42)
    #expect(await iterator.next() == nil)
}

@Test func imageFailureDoesNotCancelTheNativeRequest() async {
    let gate = CallbackGate<Int> { _ in Issue.record("Image failure cancelled the native request") }
    await #expect(throws: CancellationError.self) {
        _ = try await withCheckedThrowingContinuation { continuation in
            gate.install(continuation)
            gate.finish(.failure(CancellationError()))
            gate.setRequest(42)
        }
    }
}
