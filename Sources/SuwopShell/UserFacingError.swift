import Foundation

/// An app-authored error whose description never carries asset names, file paths,
/// identifiers or server text.
public protocol UserFacingError: LocalizedError {}

public extension ShellFailure {
    init(executionError: any Error, failureMessage: String? = nil) {
        self = executionError is CancellationError ? .cancelled :
            .failed(failureMessage ?? executionError.userFacingMessage)
    }
}

public extension Error {
    /// Text that may be shown or handed to Rust. Foundation and PhotoKit descriptions can
    /// embed file names, so foreign errors keep only their code, and their domain only
    /// when it is a known system domain.
    var userFacingMessage: String {
        if let error = self as? any UserFacingError, let message = error.errorDescription {
            return message
        }
        let error = self as NSError
        switch (error.domain, error.code) {
        case (NSURLErrorDomain, NSURLErrorNotConnectedToInternet), (NSURLErrorDomain, NSURLErrorNetworkConnectionLost):
            return "ネットワークに接続できません。接続を確認してから再試行してください。"
        case (NSURLErrorDomain, NSURLErrorTimedOut):
            return "通信が時間内に完了しませんでした。通信状態を確認してから再試行してください。"
        case (NSCocoaErrorDomain, NSFileWriteOutOfSpaceError):
            return "端末の空き容量が不足しています。"
        case let (domain, code) where systemDomains.contains(domain):
            return "処理を完了できませんでした（\(domain) \(code)）。"
        default:
            return "処理を完了できませんでした（コード \(error.code)）。"
        }
    }
}

private let systemDomains: Set<String> = [
    NSCocoaErrorDomain, NSURLErrorDomain, NSPOSIXErrorDomain, NSOSStatusErrorDomain, "PHPhotosErrorDomain",
]
