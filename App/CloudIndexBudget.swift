import Foundation

/// PhotoKit may retain downloaded originals in Photos even when we only
/// stream them. Observe the local volume before and during a cloud read.
/// This is a stop signal, not a reservation or a size estimate for the asset.
enum CloudIndexBudget {
    #if os(macOS)
        static let reserve = 10 * 1024 * 1024 * 1024
    #else
        static let reserve = 2 * 1024 * 1024 * 1024
    #endif

    static func permits(free: Int?, opportunistic: Int64?) -> Bool {
        guard let free, free > reserve else { return false }
        return opportunistic.map { $0 > 512 * 1024 * 1024 } ?? true
    }

    static func available() -> Bool {
        let volume = FileManager.default.temporaryDirectory
        let values = try? volume.resourceValues(forKeys: [
            .volumeAvailableCapacityKey, .volumeAvailableCapacityForOpportunisticUsageKey,
        ])
        return permits(
            free: values?.volumeAvailableCapacity,
            opportunistic: values?.volumeAvailableCapacityForOpportunisticUsage
        )
    }

    static func run(
        check: @escaping @Sendable () -> Bool = { available() },
        interval: Duration = .seconds(5),
        read: @escaping @Sendable () async throws -> Bool
    ) async throws -> Bool {
        try Task.checkCancellation()
        guard check() else { return false }
        return try await withThrowingTaskGroup(of: Bool.self) { group in
            defer { group.cancelAll() }
            group.addTask { try await read() }
            group.addTask {
                repeat {
                    try await Task.sleep(for: interval)
                } while check()
                return false
            }
            return try await group.next() ?? false
        }
    }
}
