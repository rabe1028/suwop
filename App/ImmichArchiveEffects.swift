import SuwopShell

extension AppleShell {
    func submissionPermit(
        for request: HttpRequest, receivedAt receipt: ShellOperation.Receipt?
    ) async throws -> NativeSubmissionPermit? {
        guard request.immichVisibilityAuthorization == nil || request.immichArchiveAuthorization == nil else {
            throw CancellationError()
        }
        if let authorization = request.immichVisibilityAuthorization {
            guard let receipt else { throw CancellationError() }
            return try await immichLockedAccess.visibilitySubmission(authorization, receivedAt: receipt)
        }
        if let authorization = request.immichArchiveAuthorization {
            return try await archiveAccess.submission(authorization, request: request)
        }
        return nil
    }

    func confirmImmichArchive(_ prompt: ImmichArchivePrompt, context: ContentPresentationContext) async throws -> Bool {
        guard context.permits(), await archiveAccess.permits(prompt) else { return false }
        let result = try await presentArchiveConfirmation(prompt, context)
        guard context.permits(), await archiveAccess.permits(prompt) else { return false }
        return result
    }
}
