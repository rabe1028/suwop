import Foundation
import SuwopShell

extension LibraryQuery {
    static func seeded(_ directory: URL, count: Int) async throws -> LibraryQuery {
        try await Task.detached {
            let query = try LibraryQuery(root: directory.appendingPathComponent("Window"))
            let data = try JSONSerialization.data(withJSONObject: ["count": count, "zone": TimeZone.current.identifier])
            guard let input = String(data: data, encoding: .utf8) else { throw SuwopError("Invalid fixture") }
            _ = try await query.fixtureCommand(247, input: input)
            return query
        }.value
    }
}
