import Foundation
import Photos
import SuwopShell

enum LivePhotoFiles {
    @MainActor static func read(_ urls: [URL]) async throws -> PHLivePhoto {
        // Older PhotoKit SDKs do not mark PHLivePhoto Sendable. Move a
        // secure value archive across executors, then restore on MainActor.
        let gate = CallbackGate<Data> { PHLivePhoto.cancelRequest(withRequestID: $0) }
        let archive = try await withTaskCancellationHandler {
            try Task.checkCancellation()
            return try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Data, Error>) in
                gate.install(continuation)
                let id = PHLivePhoto.request(
                    withResourceFileURLs: urls,
                    placeholderImage: nil,
                    targetSize: .zero,
                    contentMode: .aspectFit
                ) { @Sendable live, info in
                    if (info[PHLivePhotoInfoIsDegradedKey] as? Bool) == true {
                        return
                    }
                    if let live {
                        do {
                            try gate.finish(.success(NSKeyedArchiver.archivedData(
                                withRootObject: live, requiringSecureCoding: true
                            )))
                        } catch { gate.finish(.failure(error)) }
                    } else {
                        gate
                            .finish(.failure((info[PHLivePhotoInfoErrorKey] as? Error) ??
                                    SuwopError("Live Photo を読み込めません。")))
                    }
                }
                gate.setRequest(id)
            }
        } onCancel: { gate.cancel() }
        guard let live = try NSKeyedUnarchiver.unarchivedObject(ofClass: PHLivePhoto.self, from: archive) else {
            throw SuwopError("Live Photo を復元できません。")
        }
        return live
    }
}
