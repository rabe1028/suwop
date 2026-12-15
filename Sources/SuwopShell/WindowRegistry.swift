import Foundation

@MainActor public final class WindowRegistry {
    private let windows = NSHashTable<PhotoWindow>.weakObjects()
    private var pending: Task<Void, Never>?
    private var latest: Int64 = -1

    public init() {}

    public func register(_ window: PhotoWindow) {
        windows.add(window)
    }

    public func changed(_ seq: Int64) {
        guard seq > latest else { return }
        latest = seq
        guard pending == nil else { return }
        pending = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(80))
            guard let self else { return }
            while true {
                let target = latest
                for window in windows.allObjects {
                    await window.refresh(sinceLayoutBelow: target)
                }
                if target == latest {
                    break
                }
            }
            pending = nil
        }
    }
}
