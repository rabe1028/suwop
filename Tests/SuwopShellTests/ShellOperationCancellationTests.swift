import SuwopShell
import Testing

@Test @MainActor func cancelledShellOperationsUseTheGeneratedPolicy() async throws {
    for (type, completes) in [
        ("releaseImportStaging", true),
        ("releaseImmichLockedMediaGeneration", true),
        ("randomId", false),
    ] {
        let operation = try JSONValue.object(["type": .string(type)]).decode(ShellOperation.self)
        let task = Task { @MainActor in
            #expect(Task.isCancelled)
            try operation.checkCancellation()
            return operation.type
        }
        task.cancel()
        if completes {
            #expect(try await task.value == type)
        } else {
            await #expect(throws: CancellationError.self) { try await task.value }
        }
    }
}
