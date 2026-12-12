import CSuwop
import Foundation

public protocol WindowReading: Sendable {
    func layout(_ request: GalleryLayout) async throws -> WindowLayout
    func sections(_ request: DateSections) async throws -> SectionPage
    func page(_ request: GalleryPage) async throws -> TilePage
    func delta(_ request: WindowDelta) async throws -> WindowDeltaReply
}

public final class LibraryQuery: WindowReading {
    private let handle: UInt64
    private let queue = OperationQueue()
    private let workers = DispatchQueue(label: "jp.rabe1028.suwop.query", qos: .userInitiated, attributes: .concurrent)

    public init(root: URL) throws {
        handle = root.path.withCString { suwop_open($0) }
        guard handle != 0 else { throw SuwopError("写真一覧を開けません。") }
        queue.maxConcurrentOperationCount = 3
        queue.underlyingQueue = workers
        queue.qualityOfService = .userInitiated
    }

    deinit { suwop_drop(handle) }

    private struct Reply<Value: Decodable>: Decodable {
        let value: Value?
        let catalogSeq: Int64?
    }

    private func submit<Value: Sendable>(_ work: @escaping @Sendable (UInt64) throws -> Value) async throws -> Value {
        try await withCheckedThrowingContinuation { continuation in
            queue.addOperation { [self] in
                continuation.resume(with: Result { try work(handle) })
            }
        }
    }

    private func read<Value: Decodable & Sendable>(
        _ kind: UInt32, _ input: some Encodable & Sendable
    ) async throws -> Value {
        try await submit { handle in
            let data = try JSONEncoder().encode(input)
            var length = 0
            let output = data.withUnsafeBytes { bytes in
                suwop_query(handle, kind, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, &length)
            }
            guard let output else { throw SuwopError("写真一覧を取得できません。") }
            defer { suwop_query_free(output, length) }
            let reply = try JSONDecoder().decode(Reply<Value>.self, from: Data(bytes: output, count: length))
            guard let value = reply.value else { throw SuwopError("写真一覧を取得できません。") }
            return value
        }
    }

    public func layout(_ request: GalleryLayout) async throws -> WindowLayout {
        try await read(1, request)
    }

    public func sections(_ request: DateSections) async throws -> SectionPage {
        try await read(2, request)
    }

    public func page(_ request: GalleryPage) async throws -> TilePage {
        try await read(3, request)
    }

    public func tiles(_ request: PhotoTiles) async throws -> TilePage {
        try await read(4, request)
    }

    public func position(_ request: PositionOf) async throws -> PhotoPosition {
        try await read(5, request)
    }

    public func delta(_ request: WindowDelta) async throws -> WindowDeltaReply {
        try await read(6, request)
    }

    public func fixtureCommand(_ action: UInt32, input: String) async throws -> Int64 {
        try await submit { handle in
            guard [247, 248].contains(action), let output = input.withCString({ suwop_call(handle, action, $0) }) else {
                throw SuwopError("測定を開始できません。")
            }
            defer { suwop_free(output) }
            let reply = try JSONDecoder().decode(Reply<Bool>.self, from: Data(String(cString: output).utf8))
            guard reply.value == true, let seq = reply.catalogSeq else { throw SuwopError("測定に失敗しました。") }
            return seq
        }
    }
}
