import Foundation
@testable import SuwopShell
import Testing

private struct TypedOperation: Decodable {
    let type: String
}

@Test func decodeFailureReportSeparatesInvalidBytesFromTypeMismatches() {
    let invalid = CoreBridge.decodeFailureReport(
        JSONValue.self, from: Data(#"{"value":[{"effect""#.utf8), action: 0
    )
    #expect(invalid.contains("action=0"))
    #expect(invalid.contains("validJSON=false"))
    #expect(invalid.contains("copiedRetryDecodes=false"))

    let payload = Data(#"{"value":{"type":1,"headers":{"x-api-key":"fixture-api-key-not-for-debug"}}}"#.utf8)
    let mismatched = CoreBridge.decodeFailureReport(
        TypedOperation.self, from: payload, action: 1
    )
    #expect(mismatched.contains("validJSON=true"))
    #expect(mismatched.contains("copiedRetryDecodes=false"))
    #expect(mismatched.contains("bytes=\(payload.count)"))
    #expect(!mismatched.contains("fixture-api-key-not-for-debug"))
    #expect(!mismatched.contains("x-api-key"))

    let decodable = CoreBridge.decodeFailureReport(
        TypedOperation.self, from: Data(#"{"value":{"type":"http"}}"#.utf8), action: 2
    )
    #expect(decodable.contains("copiedRetryDecodes=true"))
}
