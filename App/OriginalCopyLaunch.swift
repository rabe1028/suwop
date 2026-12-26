#if os(macOS)
    import Foundation
    import SuwopShell

    /// One local, digest-bound handoff for the entire process. No automatic
    /// retry after interruption: the next selection must consult the receipts.
    @MainActor enum OriginalCopyLaunch {
        private enum Mode: String, CaseIterable {
            case copy
            case audit

            var prefix: String {
                "--suwop-\(rawValue)-originals="
            }

            var invalid: SuwopError {
                switch self {
                case .copy: SuwopError("コピーの対象を確認できません。もう一度、一覧を確認してください。")
                case .audit: SuwopError("原本の確認対象を読み込めません。もう一度、一覧を確認してください。")
                }
            }
        }

        private struct Job {
            let event: [String: JSONValue]
            let refresh: Bool
        }

        private static var consumed = false

        static func run(_ model: LibraryModel) async {
            guard !consumed else { return }
            let flags = Mode.allCases.flatMap { mode in
                CommandLine.arguments.filter { $0.hasPrefix(mode.prefix) }.map { (mode, $0) }
            }
            guard flags.count == 1, let (mode, flag) = flags.first else { return }
            consumed = true
            do {
                let jobs = try claim(String(flag.dropFirst(mode.prefix.count)), mode: mode)
                try await dispatch(jobs, model: model)
            } catch is CancellationError {
                return
            } catch {
                model.errorMessage = error.userFacingMessage
            }
        }

        private static func dispatch(_ jobs: [Job], model: LibraryModel) async throws {
            var refresh = false
            for job in jobs {
                while !model.canStartWork || model.isBusy {
                    try await Task.sleep(for: .seconds(1))
                }
                try Task.checkCancellation()
                guard model.errorMessage == nil else { return }
                guard CloudIndexBudget.available(), !ProcessInfo.processInfo.isLowPowerModeEnabled,
                      [.nominal, .fair].contains(ProcessInfo.processInfo.thermalState)
                else {
                    throw SuwopError("空き容量、電源、温度を確認してください。指定された処理を停止しました。")
                }
                var event = job.event
                if event["type"] == .string("copyOriginals") {
                    event["now"] = .number(Date().timeIntervalSince1970)
                }
                let success: Bool = await withCheckedContinuation { continuation in
                    let window = event["type"] == .string("inspectOriginals") ? CloudIndexWindow() : nil
                    CloudIndexWindow.$current.withValue(window) {
                        model.send(event) { continuation.resume(returning: $0) }
                    }
                }
                if !success, event["type"] == .string("repairRawStack") {
                    // The POST may have committed even when its response was lost.
                    model.copiesNeedRefresh = true
                    if model.canStartWork, !model.isBusy {
                        model.copiesNeedRefresh = false
                        model.refresh(preservingError: true)
                    }
                }
                guard success else { return }
                if job.refresh {
                    refresh = true
                    model.copiesNeedRefresh = true
                }
                try await Task.sleep(for: .seconds(1))
            }
            if refresh, model.canStartWork, !model.isBusy {
                model.copiesNeedRefresh = false
                model.refresh(preservingError: true)
            }
        }

        private static func claim(_ digest: String, mode: Mode) throws -> [Job] {
            guard digest.utf8.count == 64,
                  digest.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { throw mode.invalid }
            let url = URL.applicationSupportDirectory.appending(path: "Suwop/\(mode.rawValue)-\(digest).json")
            let info = try url.resourceValues(forKeys: [
                .isRegularFileKey,
                .isSymbolicLinkKey,
                .fileSizeKey,
                .creationDateKey,
            ])
            guard info.isRegularFile == true, info.isSymbolicLink != true,
                  let size = info.fileSize, size <= 1_048_576,
                  let created = info.creationDate, (0 ... 300).contains(Date().timeIntervalSince(created))
            else { throw mode.invalid }
            let data = try Data(contentsOf: url)
            guard data.count == size, let text = String(data: data, encoding: .ascii),
                  try CoreBridge.utility(31, input: .string(text)).string == digest,
                  case let .array(items) = try JSONDecoder().decode(JSONValue.self, from: data),
                  (1 ... 100).contains(items.count) else { throw mode.invalid }
            let jobs = try items.map { item in
                switch mode {
                case .copy: try copyJob(item, invalid: mode.invalid)
                case .audit: try auditJob(item, invalid: mode.invalid)
                }
            }
            try FileManager.default.removeItem(at: url)
            return jobs
        }

        private static func copyJob(_ item: JSONValue, invalid: SuwopError) throws -> Job {
            guard case let .object(fields) = item, fields["action"] == nil else { throw invalid }
            if let id = item["verifyReceipt"].string {
                return Job(event: [
                    "type": .string("verifyOriginals"), "keys": item["keys"],
                    "id": .string(id), "workspace": .string(UUID().uuidString),
                ], refresh: true)
            }
            return Job(event: [
                "type": .string("copyOriginals"), "keys": item["keys"], "destination": item["destination"],
                "revision": item["revision"], "originals": item["originals"], "id": .string(UUID().uuidString),
            ], refresh: true)
        }

        private static func auditJob(_ item: JSONValue, invalid: SuwopError) throws -> Job {
            guard case let .object(fields) = item,
                  let action = item["action"].string,
                  item["revision"].string != nil,
                  let keys = try? item["keys"].decode([AssetKey].self), keys.count == 1, keys.first?.provider == .apple,
                  (try? item["destination"].decode(GalleryDestinationKey.self)) != nil
            else { throw invalid }
            let common: Set = ["action", "keys", "revision", "destination"]
            var event: [String: JSONValue] = [
                "keys": item["keys"], "revision": item["revision"], "destination": item["destination"],
                "id": .string(UUID().uuidString),
            ]
            switch action {
            case "inspect":
                guard Set(fields.keys) == common else { throw invalid }
                event["type"] = .string("inspectOriginals")
                return Job(event: event, refresh: false)
            case "stack":
                guard Set(fields.keys) == common.union(["jpeg", "raw"]),
                      (try? item["jpeg"].decode(AssetKey.self)) != nil,
                      (try? item["raw"].decode(AssetKey.self)) != nil
                else { throw invalid }
                event["type"] = .string("repairRawStack")
                event["jpeg"] = item["jpeg"]
                event["raw"] = item["raw"]
                return Job(event: event, refresh: true)
            default:
                throw invalid
            }
        }
    }
#endif
