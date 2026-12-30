import AVFoundation
import Foundation
import os
import Photos
import SuwopShell

/// Copies of the verified originals. They belong to one page and are gone once it stops playing.
@MainActor final class PageOriginals {
    let sources: [AssetKey]
    let kind: PlaybackKind
    private(set) var files: [URL] = []
    private let workspaces: OperationWorkspaces
    private var directory: String?

    init(_ plan: PlaybackPlan, in workspaces: OperationWorkspaces) async throws {
        sources = plan.sourceKeys
        kind = plan.kind
        self.workspaces = workspaces
        let directory = try workspaces.create(id: UUID().uuidString)
        self.directory = directory
        do {
            for (index, path) in plan.files.enumerated() {
                let original = URL(fileURLWithPath: path)
                let copy = URL(fileURLWithPath: directory)
                    .appendingPathComponent("\(index)").appendingPathComponent(original.lastPathComponent)
                try await NativeFileCopy.copy(from: original, to: copy)
                files.append(copy)
            }
        } catch {
            discard()
            throw error
        }
    }

    func discard() {
        if let directory {
            try? workspaces.remove(path: directory)
        }
        directory = nil
    }

    func content() async throws -> PageContent {
        switch kind {
        case .video:
            guard let file = files.first, files.count == 1 else { throw SuwopError("動画の原本を確認できません。") }
            let asset = AVURLAsset(url: file)
            guard try await asset.load(.isPlayable) else { throw SuwopError("この形式の動画を再生できません。") }
            return .movie(AVPlayerItem(asset: asset), repeats: false)
        case .live:
            guard files.count == 2 else { throw SuwopError("Live Photo の原本を確認できません。") }
            return try await .live(LivePhotoFiles.read(files))
        }
    }
}

/// Reports the share of all files that has arrived. A file of unknown size leaves it open.
final class DownloadMeter: Sendable {
    private struct State {
        var received: [UUID: Int64] = [:]
        var expected: [UUID: Int64] = [:]
        var reported = -1
    }

    private let state = OSAllocatedUnfairLock(initialState: State())
    private let report: @Sendable (Double) -> Void

    init(report: @escaping @Sendable (Double) -> Void) {
        self.report = report
    }

    func receive(_ download: UUID, received: Int64, expected: Int64) {
        let fraction: Double? = state.withLock { state in
            state.received[download] = received
            state.expected[download] = expected
            guard state.expected.values.allSatisfy({ $0 > 0 }) else { return nil }
            let share = Double(state.received.values.reduce(0, +)) / Double(state.expected.values.reduce(0, +))
            let percent = Int(min(1, share) * 100)
            guard percent != state.reported else { return nil }
            state.reported = percent
            return Double(percent) / 100
        }
        if let fraction {
            report(fraction)
        }
    }
}

extension LibraryModel {
    /// Reads originals the way that every other operation does: Rust checks the access, downloads and
    /// compares the content. The page then keeps its own copy, so the library is free while it plays.
    func pageOriginals(_ media: PageMedia, progress: @escaping PagePlayback.Progress) async throws -> PageOriginals {
        guard let shell else { throw SuwopError("入出力が利用できません。") }
        while shell.playback.handOver != nil {
            try await Task.sleep(for: .milliseconds(20))
        }
        guard canStartWork, !isBusy else { throw SuwopError("ほかの操作が終わってから、もう一度再生してください。") }
        var originals: PageOriginals?
        shell.playback.handOver = { plan in
            guard plan.kind == media.kind, !plan.sourceKeys.isEmpty,
                  Set(plan.sourceKeys).isSubset(of: media.members), !plan.sourceKeys.contains(where: self.isReadOnly)
            else { throw SuwopError("再生する写真の原本を確認できません。") }
            originals = try await PageOriginals(plan, in: shell.operationWorkspaces)
        }
        defer { shell.playback.handOver = nil }
        let meter = DownloadMeter { fraction in Task { @MainActor in progress(fraction) } }
        let isComplete = try await play(media.members) { meter.receive($0, received: $1, expected: $2) }
        guard let originals else { throw SuwopError(view?.error ?? "再生用の原本を取得できませんでした。") }
        guard isComplete, !Task.isCancelled else {
            originals.discard()
            throw CancellationError()
        }
        return originals
    }

    private func play(
        _ keys: [AssetKey], observer: @escaping BoundedHTTPData.DownloadObserver
    ) async throws -> Bool {
        let event: [String: JSONValue] = try [
            "type": .string("play"),
            "keys": .from(keys),
            "id": .string(UUID().uuidString),
        ]
        let issued = IssuedWork()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                BoundedHTTPData.$downloadObserver.withValue(observer) {
                    send(event, quietly: true) { continuation.resume(returning: $0) }
                }
                issued.work = work
            }
        } onCancel: {
            Task { @MainActor in issued.work?.cancel() }
        }
    }
}

@MainActor private final class IssuedWork {
    var work: Task<Void, Never>?
}
