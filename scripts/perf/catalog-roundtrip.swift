import Darwin
import Foundation
import os

private struct Envelope: Decodable {
    let value: JSONValue
}

private func footprint() -> UInt64 {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
    let result = withUnsafeMutablePointer(to: &info) {
        $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
            task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
        }
    }
    precondition(result == KERN_SUCCESS, "TASK_VM_INFO unavailable")
    return info.phys_footprint
}

private struct Peak {
    private let queue = DispatchQueue(label: "catalog-footprint")
    private let timer: DispatchSourceTimer
    private let initial: UInt64
    private let maximum: OSAllocatedUnfairLock<UInt64>

    init() {
        let initial = footprint()
        self.initial = initial
        let maximum = OSAllocatedUnfairLock(initialState: initial)
        self.maximum = maximum
        timer = DispatchSource.makeTimerSource(queue: queue)
        timer.schedule(deadline: .now() + .milliseconds(1), repeating: .milliseconds(1), leeway: .nanoseconds(0))
        timer.setEventHandler {
            let current = footprint()
            maximum.withLock { $0 = max($0, current) }
        }
        timer.resume()
    }

    func finish(_ name: String) {
        let final = footprint()
        timer.cancel()
        queue.sync {}
        let peak = maximum.withLock { max($0, final) }
        print("catalog,\(name),footprint_peak_bytes,\(peak - initial)")
        print("catalog,\(name),footprint_baseline_bytes,\(initial)")
    }
}

private enum CPUClock {
    case thread, process

    var nanoseconds: UInt64 {
        switch self {
        case .thread:
            return clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
        case .process:
            var usage = rusage()
            precondition(getrusage(RUSAGE_SELF, &usage) == 0, "RUSAGE_SELF unavailable")
            return (UInt64(usage.ru_utime.tv_sec) + UInt64(usage.ru_stime.tv_sec)) * 1_000_000_000
                + (UInt64(usage.ru_utime.tv_usec) + UInt64(usage.ru_stime.tv_usec)) * 1_000
        }
    }
}

private struct Timing {
    private let clock: CPUClock
    private let wallStart: UInt64
    private let cpuStart: UInt64

    init(_ clock: CPUClock) {
        self.clock = clock
        wallStart = DispatchTime.now().uptimeNanoseconds
        cpuStart = clock.nanoseconds
    }

    func report(_ name: String) {
        let cpu = clock.nanoseconds - cpuStart
        let wall = DispatchTime.now().uptimeNanoseconds - wallStart
        print("catalog,\(name),ms,\(Double(wall) / 1e6)")
        print("catalog,\(name),cpu_ms,\(Double(cpu) / 1e6)")
    }
}

private func measure<T>(_ name: String, _ work: () throws -> T) rethrows -> T {
    let peak = Peak()
    let timing = Timing(.thread)
    let value = try work()
    timing.report(name)
    withExtendedLifetime(value) { peak.finish(name) }
    return value
}

private func measureAsync<T>(_ name: String, _ work: () async throws -> T) async rethrows -> T {
    let peak = Peak()
    let timing = Timing(.process)
    let value = try await work()
    timing.report(name)
    withExtendedLifetime(value) { peak.finish(name) }
    return value
}

private func decode(_ bytes: Data) throws -> JSONValue {
    try Wire.decoder().decode(Envelope.self, from: bytes).value
}

private func utf8(_ data: Data) {
    guard let text = String(data: data, encoding: .utf8) else { preconditionFailure("invalid fixture encoding") }
    text.withCString { precondition($0.pointee != 0) }
}

private func slices(_ directory: URL, root: URL) throws {
    let effect = try Data(contentsOf: directory.appendingPathComponent("effect.json"))
    let tree = try measure("persist.swift_effect_tree") { try decode(effect) }
    let requests = try measure("persist.swift_effect_typed") { try tree.decode([EffectRequest].self) }
    let data = try operation(requests, "persist").1
    let command: JSONValue = .object(["state": data, "type": .string("persist")])
    let request: JSONValue = .object(["root": .string(root.path), "command": command])
    let requestBytes = try measure("persist.swift_request_encode") { try Wire.encoder().encode(request) }
    measure("persist.swift_request_utf8") { utf8(requestBytes) }

    let serialized = try Data(contentsOf: directory.appendingPathComponent("read.json"))
    let read = try measure("read.swift_parse") { try decode(serialized) }
    let response: JSONValue = .object([
        "id": .number(1), "response": .object(["value": read, "error": .null]),
    ])
    let reply = try measure("read.swift_reply_encode") { try Wire.encoder().encode(response) }
    measure("read.swift_reply_utf8") { utf8(reply) }
    try verifyFingerprints(read)
}

private func operation(_ requests: [EffectRequest], _ expected: String) throws -> (EffectRequest, JSONValue) {
    guard requests.count == 1, let request = requests.first, let io = request.effect["Io"], io.type == expected else {
        throw SuwopError("Expected \(expected) in benchmark")
    }
    return (request, io.data ?? .null)
}

private let initialize: JSONValue = .object(["type": .string("initialize"), "scope": .string("test")])

private func verifyFingerprints(_ state: JSONValue) throws {
    guard case let .array(snapshots) = state["snapshots"], snapshots.count == 1,
          case let .array(assets) = snapshots[0]["assets"], assets.count == 100_000,
          assets.prefix(20).allSatisfy({ asset in
              guard case let .array(resources) = asset["resources"], resources.count == 1 else { return false }
              return resources[0]["sha1"].string == String(repeating: "a", count: 40)
                  && resources[0]["bytes"] == .number(123_456) && asset["inventoryComplete"] == .bool(true)
          }),
          assets.dropFirst(20).allSatisfy({ $0["inventoryComplete"] == .bool(false) })
    else { throw SuwopError("Expected 20 newly fingerprinted assets in the 100k fixture") }
}

private func read(_ store: LocalStore) async throws {
    let runtime = try RustRuntime()
    let value = try await measureAsync("read.swift_runtime_total") {
        let issue = Timing(.process)
        let (request, _) = try await operation(runtime.update(initialize), "readState")
        issue.report("read.runtime_issue_read")

        let local = Timing(.process)
        let value = try await store.read()
        local.report("read.runtime_local_store")

        let resolve = Timing(.process)
        _ = try await operation(runtime.resolve(request, value: value, error: nil), "persist")
        resolve.report("read.runtime_resolve_including_next_effect")
        return value
    }
    try verifyFingerprints(value)
}

private func prepareIndex(_ runtime: RustRuntime, directory: URL) async throws -> EffectRequest {
    let (load, _) = try await operation(runtime.update(initialize), "readState")
    let (initialSave, _) = try await operation(runtime.resolve(load, value: .null, error: nil), "persist")
    _ = try await runtime.resolve(initialSave, value: .null, error: nil)

    let snapshot = try Wire.decoder().decode(
        JSONValue.self, from: Data(contentsOf: directory.appendingPathComponent("scan.json"))
    )
    guard case let .object(fields) = snapshot, case let .array(assets) = snapshot["assets"] else {
        throw SuwopError("Invalid benchmark scan")
    }
    var preview = fields
    preview["assets"] = .array(Array(assets.prefix(32)))
    preview["access"] = .string("limited")
    let (smallScan, _) = try await operation(runtime.update(.object([
        "type": .string("refresh"), "permission": .bool(true), "now": .number(0),
    ])), "appleScan")
    let (fullScan, _) = try await operation(
        runtime.resolve(smallScan, value: .object(["preview": .object(preview)]), error: nil), "appleScan"
    )
    let (scanSave, _) = try await operation(runtime.resolve(fullScan, value: snapshot, error: nil), "persist")
    _ = try await runtime.resolve(scanSave, value: .null, error: nil)

    let (workspace, _) = try await operation(runtime.update(.object([
        "type": .string("index"), "id": .string("catalog-benchmark"),
    ])), "workspace")
    var next = try await runtime.resolve(workspace, value: .string("/tmp/synthetic-index"), error: nil)
    let bundles = try Wire.decoder().decode(
        [JSONValue].self, from: Data(contentsOf: directory.appendingPathComponent("exports.json"))
    )
    for (index, bundle) in bundles.enumerated() {
        let (export, _) = try operation(next, "appleExport")
        next = try await runtime.resolve(export, value: bundle, error: nil)
        if index == 0 {
            let (firstCheckpoint, _) = try operation(next, "persist")
            // Only the measured checkpoint writes SQLite, so its database still lacks all 20 fingerprints.
            next = try await runtime.resolve(firstCheckpoint, value: .null, error: nil)
        }
    }
    return try operation(next, "appleExport").0
}

private func persist(_ store: LocalStore, directory: URL) async throws {
    let runtime = try RustRuntime()
    let export = try await prepareIndex(runtime, directory: directory)
    try await measureAsync("persist.swift_runtime_total") {
        let emit = Timing(.process)
        let (request, state) = try await operation(
            runtime.resolve(export, value: nil, error: .failed("Synthetic export skipped")), "persist"
        )
        emit.report("persist.runtime_emit_effect")
        let local = Timing(.process)
        try await store.persist(state)
        local.report("persist.runtime_local_store")
        let ack = Timing(.process)
        _ = try await operation(runtime.resolve(request, value: .null, error: nil), "appleExport")
        ack.report("persist.runtime_ack")
    }
}

@main
enum CatalogRoundtrip {
    static func main() async throws {
        let arguments = CommandLine.arguments
        precondition(arguments.count == 4)
        let directory = URL(fileURLWithPath: arguments[2], isDirectory: true)
        let root = URL(fileURLWithPath: arguments[3], isDirectory: true)
        switch arguments[1] {
        case "slices": try slices(directory, root: root)
        case "persist": try await persist(LocalStore(root: root), directory: directory)
        case "read": try await read(LocalStore(root: root))
        default: preconditionFailure("Unknown catalog benchmark mode")
        }
    }
}
