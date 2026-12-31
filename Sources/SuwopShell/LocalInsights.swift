import Foundation

public extension LocalStore {
    func pendingInsights(
        _ kind: InsightKind, version: Int, after: Int64? = nil, limit: Int = 64
    ) async throws -> InsightPage {
        try await call(.object([
            "type": .string("pendingInsights"), "kind": .from(kind), "version": .number(Double(version)),
            "after": .from(after), "limit": .number(Double(limit)),
        ])).decode(InsightPage.self)
    }

    func submitInsights(_ results: [InsightResult], version: Int) async throws -> InsightReceipt {
        try await call(.object([
            "type": .string("submitInsights"), "version": .number(Double(version)), "results": .from(results),
        ])).decode(InsightReceipt.self)
    }

    func insightProgress(_ kind: InsightKind, version: Int) async throws -> InsightProgress {
        try await call(.object([
            "type": .string("insightProgress"), "kind": .from(kind), "version": .number(Double(version)),
        ])).decode(InsightProgress.self)
    }

    func retryFailedInsights(_ kind: InsightKind) async throws {
        _ = try await call(.object(["type": .string("retryFailedInsights"), "kind": .from(kind)]))
    }
}
