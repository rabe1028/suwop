import CryptoKit
import Foundation
import os
import Photos

func fingerprint(_ id: String) -> String {
    Data(SHA256.hash(data: Data(id.utf8))).base64EncodedString()
}

func failure(_ error: Error) -> String {
    let native = error as NSError
    return "\(native.domain)/\(native.code)"
}

func authorization() -> String {
    switch PHPhotoLibrary.authorizationStatus(for: .readWrite) {
    case .authorized: "authorized"
    case .limited: "limited"
    case .denied: "denied"
    case .restricted: "restricted"
    default: "undetermined"
    }
}

final class Signals: NSObject, PHPhotoLibraryPersistentChangesObserver, Sendable {
    private let times = OSAllocatedUnfairLock(initialState: [TimeInterval]())

    func photoLibraryPersistentChangesDidUpdate(_ photoLibrary: PHPhotoLibrary) {
        let now = ProcessInfo.processInfo.systemUptime
        times.withLock { $0.append(now) }
    }

    func milliseconds(since start: TimeInterval, through end: TimeInterval) -> [Double] {
        times.withLock { $0.filter { $0 >= start && $0 <= end }.map { ($0 - start) * 1000 } }
    }
}

struct Details: Codable {
    var inserted: [String] = []
    var updated: [String] = []
    var deleted: [String] = []
    var error: String?

    init(_ change: PHPersistentChange, _ type: PHObjectType) {
        do {
            let details = try change.changeDetails(for: type)
            inserted = details.insertedLocalIdentifiers.map(fingerprint).sorted()
            updated = details.updatedLocalIdentifiers.map(fingerprint).sorted()
            deleted = details.deletedLocalIdentifiers.map(fingerprint).sorted()
        } catch {
            self.error = failure(error)
        }
    }
}

struct Transaction: Codable {
    let token: Data
    let asset: Details
    let assetCollection: Details
    let collectionList: Details
}

func archive(_ token: PHPersistentChangeToken) throws -> Data {
    try NSKeyedArchiver.archivedData(withRootObject: token, requiringSecureCoding: true)
}

struct Window: Sendable {
    let token = PHPhotoLibrary.shared().currentChangeToken
    let start = ProcessInfo.processInfo.systemUptime
    let date = Date()
}

struct Observation: Codable {
    let operation: String
    let started: Date
    let access: String
    let operationError: String?
    let completionMs: Double?
    let windowMs: Double
    let callbacksMs: [Double]
    var before: Data?
    var after: Data?
    var history: [Transaction] = []
    var historyError: String?

    init(
        _ operation: String,
        _ window: Window,
        _ signals: Signals,
        completed: TimeInterval? = nil,
        error: String? = nil
    ) {
        self.operation = operation
        started = window.date
        access = authorization()
        operationError = error
        completionMs = completed.map { ($0 - window.start) * 1000 }
        let library = PHPhotoLibrary.shared()
        let token = library.currentChangeToken
        let end = ProcessInfo.processInfo.systemUptime
        windowMs = (end - window.start) * 1000
        callbacksMs = signals.milliseconds(since: window.start, through: end)
        do {
            before = try archive(window.token)
            after = try archive(token)
            for change in try library.fetchPersistentChanges(since: window.token) {
                try history.append(Transaction(
                    token: archive(change.changeToken),
                    asset: Details(change, .asset),
                    assetCollection: Details(change, .assetCollection),
                    collectionList: Details(change, .collectionList)
                ))
            }
        } catch {
            historyError = failure(error)
        }
    }
}
