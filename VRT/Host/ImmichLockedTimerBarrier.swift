import SuwopShell

@MainActor final class ImmichLockedTimerBarrier {
    private(set) var timers: [ImmichLockedTimer] = []
    private var pending: [Int: CheckedContinuation<Void, Never>] = [:]

    func wait(_ timer: ImmichLockedTimer) async {
        let index = timers.count
        timers.append(timer)
        // Cancellation-insensitive so tests can deliver an old timer callback.
        await withCheckedContinuation { pending[index] = $0 }
    }

    func release(_ index: Int) {
        pending.removeValue(forKey: index)?.resume()
    }

    func releaseAll() {
        let continuations = pending.values
        pending.removeAll()
        for continuation in continuations {
            continuation.resume()
        }
    }
}
