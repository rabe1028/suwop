import Foundation
import LocalAuthentication
import SuwopShell

/// Native authentication evidence only. Rust owns the purpose, challenge and
/// resulting viewing grant; successful callbacks never unlock a view directly.
@MainActor final class DeviceOwnerAuthentication {
    typealias Reply = @Sendable (ProtectedAuthOutcome) -> Void

    struct Evaluation {
        let start: @MainActor (String, @escaping Reply) -> Bool
        var invalidate: @MainActor () -> Void = {}

        @MainActor static func system() -> Self {
            let context = LAContext()
            return Self(start: { reason, reply in
                var failure: NSError?
                guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &failure) else { return false }
                context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { success, error in
                    let code = (error as? LAError)?.code
                    let cancelled = code == .userCancel || code == .appCancel || code == .systemCancel
                    reply(success && error == nil ? .success : cancelled ? .cancelled : .failed)
                }
                return true
            }, invalidate: { context.invalidate() })
        }
    }

    var makeEvaluation: @MainActor () -> Evaluation = Evaluation.system
    private var evaluation: Evaluation?
    private var attemptID: UUID?
    private var waiting: CheckedContinuation<Bool, Never>?
    private(set) var lastOutcome: ProtectedAuthOutcome = .failed

    func authenticate(reason: String) async -> Bool {
        guard waiting == nil, !reason.isEmpty, !Task.isCancelled else { return false }
        let id = UUID()
        return await withTaskCancellationHandler {
            guard !Task.isCancelled else { return false }
            return await withCheckedContinuation { continuation in
                attemptID = id
                waiting = continuation
                let evaluation = makeEvaluation()
                self.evaluation = evaluation
                if !evaluation.start(reason, { [weak self] outcome in
                    Task { @MainActor in self?.finish(id: id, outcome: outcome) }
                }) {
                    finish(id: id, outcome: .unavailable)
                }
            }
        } onCancel: {
            Task { @MainActor [weak self] in self?.finish(id: id, outcome: .cancelled) }
        }
    }

    func cancel() {
        guard let id = attemptID else { return }
        finish(id: id, outcome: .cancelled)
    }

    private func finish(id: UUID, outcome: ProtectedAuthOutcome) {
        guard attemptID == id, let continuation = waiting else { return }
        waiting = nil
        lastOutcome = outcome
        attemptID = nil
        evaluation?.invalidate()
        evaluation = nil
        continuation.resume(returning: outcome == .success)
    }
}
