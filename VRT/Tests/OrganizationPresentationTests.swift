import SuwopShell
@testable import SuwopVRTHost
import XCTest

@MainActor private final class OrganizationHeldNativeEffects {
    var held: CheckedContinuation<Void, Never>?
    private var heldOnce = false
    func execute(_ operation: ShellOperation) async throws -> JSONValue {
        switch operation.type {
        case "appleScanOpen":
            if !heldOnce {
                heldOnce = true
                await withCheckedContinuation { held = $0 }
            }
            return try .from(LibrarySnapshot(provider: .apple, scope: "fixture", assets: [], access: .full))
        default: throw SuwopError("Unexpected held organization fixture effect: \(operation.type)")
        }
    }
}

final class OrganizationPresentationTests: XCTestCase {
    @MainActor func testPhysicalMemberNeverFallsBackToAnotherCopyOrRevision() async throws {
        let model = try await FixtureCatalog.sample(root: FixtureCatalog.directory())
        let runtime = try XCTUnwrap(model.runtime)
        let photo = try await model.loadFixturePhoto()
        let source = try XCTUnwrap(photo.assets.first)
        let member = OrganizationMember(key: source.key, name: source.name, revision: source.revision)
        var copy = source
        copy.key.assetID = "copy"
        var revised = source
        revised.revision = "two"
        for assets in [[source, copy], [copy], [revised], []] {
            try await FixtureCatalog.scan(runtime, snapshot: LibrarySnapshot(
                provider: .apple, scope: "test", assets: assets, access: .full
            ))
            let current = await model.organizationMemberIsCurrent(member)
            XCTAssertEqual(current, assets.count == 2)
        }
        try await FixtureCatalog.scan(runtime, snapshot: LibrarySnapshot(
            provider: .apple, scope: "test", assets: [source], access: .full
        ))
        _ = try await runtime.update(.object(["type": .string("appleChanged")]))
        let revoked = await model.organizationMemberIsCurrent(member)
        XCTAssertFalse(revoked)
        do {
            try await FixtureCatalog.scan(runtime, snapshot: LibrarySnapshot(
                provider: .apple, scope: "test", assets: [source, source], access: .full
            ))
            let ambiguous = await model.organizationMemberIsCurrent(member)
            XCTAssertFalse(ambiguous)
        } catch {
            let stillRevoked = await model.organizationMemberIsCurrent(member)
            XCTAssertFalse(stillRevoked)
        }
    }

    @MainActor func testNavigationResolvesOnlyCurrentProjectionLabels() async throws {
        let model = try await FixtureCatalog.sample(root: FixtureCatalog.directory())
        let runtime = try XCTUnwrap(model.runtime)
        let query = try XCTUnwrap(model.query)
        let photo = try await model.loadFixturePhoto()
        var source = try XCTUnwrap(photo.assets.first)
        source.name = "private-name.jpg"
        source.latitude = 35
        source.longitude = 139
        try await FixtureCatalog.scan(runtime, snapshot: LibrarySnapshot(
            provider: .apple, scope: "test", assets: [source], access: .full
        ))
        let places = try await query.organizationPlaces(.init(limit: 1))
        let place = try XCTUnwrap(places.first)
        let request = OrganizationRecords(group: place.group, limit: 1)
        let current = try await query.organizationRecords(request)
        XCTAssertEqual(current.first?.member.name, source.name)
        _ = try await runtime.update(.object(["type": .string("appleChanged")]))
        let revoked = try await query.organizationRecords(request)
        let labels = try await query.organizationPlaces(.init(limit: 1))
        XCTAssertTrue(revoked.isEmpty)
        XCTAssertTrue(labels.isEmpty)
    }

    func testPersonNavigationNeverRetainsARevokedServerName() {
        let member = OrganizationMember(
            key: AssetKey(provider: .immich, scope: "server", assetID: "copy"),
            name: "copy.jpg",
            revision: "one"
        )
        var people = OrganizationPeopleView(
            groups: [
                OrganizationPersonGroup(
                    id: "server-person",
                    members: [member],
                    name: "SERVER-NAME",
                    personID: "person",
                    scope: "server"
                ),
            ],
            loaded: true,
            loading: false,
            partialCoverage: true,
            truncated: false
        )
        let route = OrganizationGroupReference.person("server-person")
        XCTAssertEqual(route.person(in: people)?.name, "SERVER-NAME")
        people.groups = []
        XCTAssertNil(route.person(in: people))
    }

    @MainActor func testLeaveAndReopenNavigationOvertakesHeldNativeWorkflow() async throws {
        let native = OrganizationHeldNativeEffects()
        let model = try LibraryModel(runtime: RustRuntime(root: FixtureCatalog.directory())) {
            try await native.execute($0)
        }
        model.send(["type": .string("initialize"), "scope": .string("fixture")])
        try await waitUntil { !model.isBusy && model.libraryReady }
        model.refresh()
        try await waitUntil { native.held != nil }
        defer { native.held?.resume()
            native.held = nil
        }
        model.refreshOrganization(now: Date(timeIntervalSince1970: 1_767_355_200))
        try await waitUntil { model.view?.organizationReference != nil }
        XCTAssertTrue(model.isBusy)
        model.endOrganizationBrowse()
        try await waitUntil { model.view?.organizationReference == nil }
        model.refreshOrganization(now: Date(timeIntervalSince1970: 1_767_441_600))
        try await waitUntil { model.view?.organizationReference != nil }
        let reopened = model.view?.organizationReference
        native.held?.resume()
        native.held = nil
        await model.untilSettled()
        XCTAssertEqual(model.view?.organizationReference?.day, reopened?.day)
        XCTAssertEqual(model.view?.organizationReference?.month, reopened?.month)
    }

    @MainActor private func waitUntil(_ condition: @MainActor () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(10)
        while !condition() {
            guard Date() < deadline else { throw SuwopError("Organization navigation fixture timed out") }
            try await Task.sleep(for: .milliseconds(10))
        }
    }
}
