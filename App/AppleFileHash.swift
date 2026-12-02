import Foundation
import SuwopShell

enum AppleFileHash {
    static func read(_ url: URL) async throws -> HashResult {
        let request = try FileHashRequest()
        let worker = Task.detached(priority: .utility) {
            try Task.checkCancellation()
            return try request.read(url)
        }
        do {
            let result = try await withTaskCancellationHandler {
                try await worker.value
            } onCancel: {
                request.cancel()
                worker.cancel()
            }
            try Task.checkCancellation()
            return result
        } catch {
            try Task.checkCancellation()
            throw error
        }
    }
}
