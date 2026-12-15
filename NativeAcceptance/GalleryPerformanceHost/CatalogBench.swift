import CSuwop
import Darwin
import SwiftUI

func runCatalogBench(size: String) async -> Never {
    await Task.detached {
        guard let result = size.withCString({ suwop_call(0, 246, $0) }) else { exit(1) }
        let reply = String(cString: result)
        suwop_free(result)
        FileHandle.standardOutput.write(Data("SUWOP_RESULT=\(reply)\n".utf8))
    }.value
    exit(0)
}

#if SUWOP_CORE_BENCH
    @main struct CorePerformanceApp: App {
        var body: some Scene {
            WindowGroup {
                ProgressView().task {
                    guard let size = ProcessInfo.processInfo.environment["SUWOP_CATALOG_BENCH"] else { exit(1) }
                    await runCatalogBench(size: size)
                }
            }
        }
    }
#endif
