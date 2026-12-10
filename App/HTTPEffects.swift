import SuwopShell

extension AppleShell {
    func transferDeletion(_ data: JSONValue, context: ContentPresentationContext) async throws -> JSONValue {
        let request = try data.decode(HttpRequest.self)
        let permit = try TransferSubmission.permit(
            request: request, context: context, owner: presentationEpoch, gate: amazonSubmission
        )
        return try await .from(executeHTTP(request, preparedSubmission: permit))
    }

    func executeHTTP(
        _ request: HttpRequest,
        preparedSubmission: NativeSubmissionPermit? = nil,
        receivedAt receipt: ShellOperation.Receipt? = nil
    ) async throws -> HttpResponse {
        let submission: NativeSubmissionPermit? = if let preparedSubmission {
            preparedSubmission
        } else {
            try await submissionPermit(for: request, receivedAt: receipt)
        }
        return try await httpTransport(request, submission)
    }

    func authorizedHTTP(
        _ request: HttpRequest, context: ContentPresentationContext, receivedAt receipt: ShellOperation.Receipt
    ) async throws -> JSONValue {
        if request.immichVisibilityAuthorization != nil || request.immichArchiveAuthorization != nil {
            return try await .from(executeHTTP(request, receivedAt: receipt))
        }
        guard let authorization = request.ordinaryContentAuthorization else {
            return try await .from(executeHTTP(request))
        }
        _ = try await ordinaryContent.validate(
            keys: authorization.sourceKeys,
            context: context,
            expectedRevision: authorization.expectedRevision,
            purpose: authorization.purpose
        )
        let response = try await executeHTTP(request)
        _ = try await ordinaryContent.validate(
            keys: authorization.sourceKeys,
            context: context,
            expectedRevision: authorization.expectedRevision,
            purpose: authorization.purpose
        )
        return try .from(response)
    }
}
