import CoreGraphics
import CryptoKit
import Foundation
import ImageIO
import XCTest

final class FlowReviewRunner: XCTestCase {
    private var actionIssues: [String]?

    override func record(_ issue: XCTIssue) {
        guard actionIssues != nil else {
            super.record(issue)
            return
        }
        actionIssues?.append(issue.compactDescription)
    }

    @MainActor func testPlan() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let planFile = environment["FLOWREVIEW_PLAN"], let outDirectory = environment["FLOWREVIEW_OUT"] else {
            throw XCTSkip("TEST_RUNNER_FLOWREVIEW_PLAN and TEST_RUNNER_FLOWREVIEW_OUT select a flowreview plan.")
        }
        let appSHA = try XCTUnwrap(environment["FLOWREVIEW_APP_SHA"], "TEST_RUNNER_FLOWREVIEW_APP_SHA is missing")
        let runnerSHA = try XCTUnwrap(
            environment["FLOWREVIEW_RUNNER_SHA"],
            "TEST_RUNNER_FLOWREVIEW_RUNNER_SHA is missing"
        )
        let bytes = try Data(contentsOf: URL(fileURLWithPath: planFile))
        let plan = try JSONDecoder().decode(Plan.self, from: bytes)
        guard plan.version == 1 else {
            throw RunnerFailure(description: "\(planFile) has plan version \(plan.version); this runner reads 1")
        }
        let output = try Output(directory: URL(fileURLWithPath: outDirectory, isDirectory: true))
        var paths: [PathTrace] = []
        for path in plan.paths {
            try paths.append(walk(path, probes: plan.probes, mask: plan.profile.mask, output: output))
        }
        let trace = Trace(
            version: 1,
            planDigest: SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined(),
            provenance: Provenance(
                appSha: appSHA, runnerSha: runnerSHA, toolchain: plan.toolchain, profile: plan.profile.id
            ),
            paths: paths
        )
        try output.write(trace, to: "trace.json")
    }

    @MainActor private func walk(
        _ path: PlannedPath, probes: [Matcher], mask: [PixelRect], output: Output
    ) throws -> PathTrace {
        let app = XCUIApplication()
        app.launchArguments = path.launch
        app.launch()
        let screen = Screen(app: app, probes: probes, mask: mask, output: output)
        let launch = try screen.arrive(
            at: path.arrive, forbid: path.forbid, timeout: Timeout.launch, name: "\(path.id)-0"
        )
        var stopped = launch.outcome != .arrived
        var steps: [StepTrace] = []
        for (index, step) in path.steps.enumerated() {
            guard !stopped else {
                let arrival = Arrival(outcome: .notRun, snapshot: nil, forbiddenTree: nil)
                steps.append(StepTrace(edge: step.edge, reach: [], waitTrees: nil, arrival: arrival))
                continue
            }
            let name = "\(path.id)-\(index + 1)"
            let (reach, waitTrees, failure) = try perform(step.actions, screen: screen, name: name)
            let arrival = if let failure {
                try Arrival(outcome: failure, snapshot: screen.capture(name), forbiddenTree: nil)
            } else {
                try screen.arrive(at: step.arrive, forbid: step.forbid, timeout: Timeout.step, name: name)
            }
            stopped = arrival.outcome != .arrived
            steps.append(StepTrace(
                edge: step.edge, reach: reach, waitTrees: waitTrees.isEmpty ? nil : waitTrees, arrival: arrival
            ))
        }
        app.terminate()
        return PathTrace(id: path.id, entry: path.entry, launch: launch, steps: steps)
    }

    @MainActor private func perform(
        _ actions: [Action], screen: Screen, name: String
    ) throws -> ([Reach], [Int: String], Outcome?) {
        var reach: [Reach] = []
        var waitTrees: [Int: String] = [:]
        let driver = Driver(screen: screen)
        for (index, action) in actions.enumerated() {
            var waitTree: Tree?
            actionIssues = []
            let result = Result { try driver.run(action) { waitTree = $0 } }
            let issues = actionIssues ?? []
            actionIssues = nil
            switch result {
            case let .success(tactic) where issues.isEmpty:
                if let tactic {
                    reach.append(Reach(action: index, tactic: tactic))
                }
                if let waitTree {
                    let file = "trees/\(name)-wait\(index).json"
                    try screen.output.write(waitTree, to: file)
                    waitTrees[index] = file
                }
            case .success:
                return (reach, waitTrees, .actionFailed(action: index, message: issues.joined(separator: "; ")))
            case let .failure(error):
                return (reach, waitTrees, .actionFailed(action: index, message: "\(error)"))
            }
        }
        return (reach, waitTrees, nil)
    }
}

private enum Timeout {
    static let launch: TimeInterval = 60
    static let step: TimeInterval = 15
    static let element: TimeInterval = 10
    static let settle: TimeInterval = 3
}

@MainActor private func poll(_ timeout: TimeInterval, until condition: () -> Bool) -> Bool {
    let deadline = ProcessInfo.processInfo.systemUptime + timeout
    while !condition() {
        guard ProcessInfo.processInfo.systemUptime < deadline else { return false }
        Thread.sleep(forTimeInterval: 0.25)
    }
    return true
}

@MainActor private func stillScreenshot(sample: () throws -> Data) throws -> (data: Data, settled: Bool) {
    var shot = try sample()
    let deadline = ProcessInfo.processInfo.systemUptime + Timeout.settle
    while true {
        let next = try sample()
        if next == shot {
            return (shot, true)
        }
        shot = next
        guard ProcessInfo.processInfo.systemUptime < deadline else { return (shot, false) }
        Thread.sleep(forTimeInterval: 0.25)
    }
}

private struct PixelRect: Decodable {
    let x: Int
    let y: Int
    let width: Int
    let height: Int
}

private func masking(_ png: Data, with mask: [PixelRect]) throws -> Data {
    guard !mask.isEmpty else { return png }
    guard let source = CGImageSourceCreateWithData(png as CFData, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
          let space = image.colorSpace ?? CGColorSpace(name: CGColorSpace.sRGB),
          let context = CGContext(
              data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0,
              space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
          )
    else { throw RunnerFailure(description: "The screenshot could not be decoded for masking") }
    context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    context.setFillColor(CGColor(gray: 0.5, alpha: 1))
    for rect in mask {
        guard rect.x + rect.width <= image.width, rect.y + rect.height <= image.height else {
            throw RunnerFailure(
                description: "Mask \(rect) lies outside the \(image.width) × \(image.height) screenshot"
            )
        }
        context.fill(CGRect(x: rect.x, y: image.height - rect.y - rect.height, width: rect.width, height: rect.height))
    }
    let output = NSMutableData()
    guard let masked = context.makeImage(),
          let destination = CGImageDestinationCreateWithData(output, "public.png" as CFString, 1, nil)
    else { throw RunnerFailure(description: "The masked screenshot could not be encoded") }
    CGImageDestinationAddImage(destination, masked, nil)
    guard CGImageDestinationFinalize(destination) else {
        throw RunnerFailure(description: "The masked screenshot could not be encoded")
    }
    return output as Data
}

private struct Plan: Decodable {
    struct Profile: Decodable {
        let id: String
        let mask: [PixelRect]
    }

    let version: Int
    let profile: Profile
    let toolchain: Toolchain
    let probes: [Matcher]
    let paths: [PlannedPath]
}

private struct Toolchain: Codable {
    let xcode: String
    let runtime: String
    let device: String
}

private struct PlannedPath: Decodable {
    let id: String
    let entry: String
    let launch: [String]
    let arrive: Identify
    let forbid: [Matcher]?
    let steps: [PlannedStep]
}

private struct PlannedStep: Decodable {
    let edge: Edge
    let actions: [Action]
    let arrive: Identify
    let forbid: [Matcher]?
}

private struct Edge: Codable {
    let from: String
    let name: String
    let to: String
}

private struct Identify: Decodable {
    let all: [Matcher]
    let any: [Matcher]
    let none: [Matcher]
}

private enum StringMatcher: Codable, Equatable, CustomStringConvertible {
    case exact(String)
    case contains(String)
    case prefix(String)

    init(from decoder: any Decoder) throws {
        let field = try decoder.singleValueContainer()
        if let text = try? field.decode(String.self), !text.isEmpty {
            self = .exact(text)
            return
        }
        if let pattern = try? field.decode([String: String].self),
           pattern.count == 1, let (key, text) = pattern.first, !text.isEmpty {
            switch key {
            case "contains":
                self = .contains(text)
                return
            case "prefix":
                self = .prefix(text)
                return
            default: break
            }
        }
        throw DecodingError.dataCorruptedError(
            in: field, debugDescription: "expected nonempty text or a map with one of contains and prefix"
        )
    }

    func encode(to encoder: any Encoder) throws {
        switch self {
        case let .exact(text): try text.encode(to: encoder)
        case let .contains(text): try ["contains": text].encode(to: encoder)
        case let .prefix(text): try ["prefix": text].encode(to: encoder)
        }
    }

    var description: String {
        switch self {
        case let .exact(text): text
        case let .contains(text): "{contains: \(text)}"
        case let .prefix(text): "{prefix: \(text)}"
        }
    }

    func matches(_ candidate: String?) -> Bool {
        guard let candidate else { return false }
        switch self {
        case let .exact(text): return candidate.utf8.elementsEqual(text.utf8)
        case let .contains(text): return candidate.range(of: text, options: .literal) != nil
        case let .prefix(text): return candidate.range(of: text, options: [.literal, .anchored]) != nil
        }
    }

    var exactText: String? {
        if case let .exact(text) = self { text } else { nil }
    }
}

private struct Matcher: Codable, Equatable, CustomStringConvertible {
    let id: StringMatcher?
    let role: String?
    let label: StringMatcher?
    let value: StringMatcher?
    let enabled: Bool?
    let hittable: Bool?
    let selected: Bool?

    var description: String {
        let fields: [(String, String?)] = [
            ("id", id?.description), ("role", role), ("label", label?.description), ("value", value?.description),
            ("enabled", enabled.map(String.init)), ("hittable", hittable.map(String.init)),
            ("selected", selected.map(String.init)),
        ]
        return "{" + fields.compactMap { key, value in value.map { "\(key): \($0)" } }.joined(separator: ", ") + "}"
    }
}

private enum Direction: String, Decodable {
    case up, down, left, right
}

private enum Action: Decodable {
    case tap(Matcher)
    case type(Matcher, text: String)
    case swipe(Direction, on: Matcher?)
    case back
    case wait(Matcher, present: Bool, hasChecks: Bool)

    private enum Key: String, CodingKey {
        case kind, target, text, direction, on, present, forbid, expect
    }

    init(from decoder: any Decoder) throws {
        let fields = try decoder.container(keyedBy: Key.self)
        switch try fields.decode(String.self, forKey: .kind) {
        case "tap": self = try .tap(fields.decode(Matcher.self, forKey: .target))
        case "type":
            self = try .type(
                fields.decode(Matcher.self, forKey: .target),
                text: fields.decode(String.self, forKey: .text)
            )
        case "swipe":
            self = try .swipe(
                fields.decode(Direction.self, forKey: .direction), on: fields.decodeIfPresent(Matcher.self, forKey: .on)
            )
        case "back": self = .back
        case "wait":
            let forbid = try fields.decodeIfPresent([Matcher].self, forKey: .forbid) ?? []
            let expect = try fields.decodeIfPresent([Matcher].self, forKey: .expect) ?? []
            self = try .wait(
                fields.decode(Matcher.self, forKey: .target),
                present: fields.decode(Bool.self, forKey: .present),
                hasChecks: !forbid.isEmpty || !expect.isEmpty
            )
        case let kind:
            throw DecodingError.dataCorruptedError(
                forKey: .kind,
                in: fields,
                debugDescription: "unknown action \(kind)"
            )
        }
    }
}

private struct Trace: Encodable {
    let version: Int
    let planDigest: String
    let provenance: Provenance
    let paths: [PathTrace]
}

private struct Provenance: Encodable {
    let appSha: String
    let runnerSha: String
    let toolchain: Toolchain
    let profile: String
}

private struct PathTrace: Encodable {
    let id: String
    let entry: String
    let launch: Arrival
    let steps: [StepTrace]
}

private struct StepTrace: Encodable {
    let edge: Edge
    let reach: [Reach]
    let waitTrees: [Int: String]?
    let arrival: Arrival
}

private struct Reach: Encodable {
    let action: Int
    let tactic: Tactic
}

private enum Tactic: String, Encodable, CaseIterable {
    case scroll
    case menuPage = "menu_page"
    case swipeUp = "swipe_up"
}

private struct Arrival: Encodable {
    let outcome: Outcome
    let snapshot: Snapshot?
    let forbiddenTree: String?
}

private enum Outcome: Encodable, Equatable {
    case arrived
    case timedOut
    case actionFailed(action: Int, message: String)
    case notRun

    private enum Key: String, CodingKey {
        case kind, action, message
    }

    func encode(to encoder: any Encoder) throws {
        var fields = encoder.container(keyedBy: Key.self)
        switch self {
        case .arrived: try fields.encode("arrived", forKey: .kind)
        case .timedOut: try fields.encode("timed_out", forKey: .kind)
        case let .actionFailed(action, message):
            try fields.encode("action_failed", forKey: .kind)
            try fields.encode(action, forKey: .action)
            try fields.encode(message, forKey: .message)
        case .notRun: try fields.encode("not_run", forKey: .kind)
        }
    }
}

private struct Snapshot: Encodable {
    let shot: String
    let tree: String
    private let settled: Bool?

    init(shot: String, tree: String, settled: Bool) {
        self.shot = shot
        self.tree = tree
        self.settled = settled ? nil : false
    }
}

private struct Tree: Encodable {
    let root: Element
    let probes: [ProbeResult]
}

private struct ProbeResult: Encodable {
    let matcher: Matcher
    let matched: Int
    let hittable: Int

    func matches(_ wanted: Bool) -> Bool {
        wanted ? hittable > 0 : matched > hittable
    }
}

private struct Frame: Encodable, Equatable {
    let x: Double
    let y: Double
    let width: Double
    let height: Double

    init(_ rect: CGRect) {
        let finite = { (value: CGFloat) in value.isFinite ? Double(value) : 0 }
        x = finite(rect.minX)
        y = finite(rect.minY)
        width = finite(rect.width)
        height = finite(rect.height)
    }

    var rect: CGRect {
        CGRect(x: x, y: y, width: width, height: height)
    }
}

private struct Element: Encodable, Equatable {
    let role: String
    let id: String?
    let label: String
    let value: String?
    let enabled: Bool
    let selected: Bool
    let frame: Frame
    let children: [Element]

    @MainActor init(_ snapshot: any XCUIElementSnapshot, withChildren: Bool = true) {
        role = Roles.name(of: snapshot.elementType)
        id = snapshot.identifier.isEmpty ? nil : snapshot.identifier
        label = snapshot.label
        value = switch snapshot.value {
        case let text as String: text
        case let number as NSNumber: number.stringValue
        default: nil
        }
        enabled = snapshot.isEnabled
        selected = snapshot.isSelected
        frame = Frame(snapshot.frame)
        children = withChildren ? snapshot.children.map { Element($0) } : []
    }

    func contains(_ matcher: Matcher) -> Bool {
        matcher.describes(self) || children.contains { $0.contains(matcher) }
    }

    func chain(to found: (Element) -> Bool) -> [Element]? {
        if found(self) {
            return [self]
        }
        for child in children {
            if let chain = child.chain(to: found) {
                return [self] + chain
            }
        }
        return nil
    }
}

private extension Matcher {
    func describes(_ element: Element) -> Bool {
        (id?.matches(element.id) ?? true) && (role == nil || element.role == role)
            && (label?.matches(element.label) ?? true) && (value?.matches(element.value) ?? true)
            && (enabled == nil || element.enabled == enabled)
            && (selected == nil || element.selected == selected)
    }

    var flagConditions: [NSPredicate] {
        [enabled.map { flag("enabled", $0) }, selected.map { flag("isSelected", $0) }].compactMap(\.self)
    }

    var exactTextConditions: [NSPredicate]? {
        guard value == nil else { return nil }
        var conditions: [NSPredicate] = []
        for (key, field) in [("identifier", id), ("label", label)] {
            guard let field else { continue }
            guard let text = field.exactText else { return nil }
            conditions.append(NSPredicate(format: "%K == %@", key, text))
        }
        return conditions
    }

    // Not CONTAINS or BEGINSWITH: they compare canonically equivalent text as equal, so they admit and drop
    // elements that the tree's literal comparison decides the other way, and they raise on a numeric value.
    @MainActor func query(in app: XCUIApplication, observe: (Element) -> Void = { _ in }) -> XCUIElementQuery? {
        let elements = app.descendants(matching: role.flatMap(Roles.type(named:)) ?? .any)
        var conditions = flagConditions
        if let exact = exactTextConditions {
            conditions += exact
        } else {
            var found: [any XCUIElementSnapshot] = []
            if let snapshot = try? app.snapshot() {
                observe(Element(snapshot))
                found = snapshot.children.flatMap(preorder)
            }
            let texts = found.filter { describes(Element($0, withChildren: false)) }.map(textIdentity(of:))
            guard !texts.isEmpty else { return nil }
            conditions.append(NSCompoundPredicate(orPredicateWithSubpredicates: texts))
        }
        guard !conditions.isEmpty else { return elements }
        return elements.matching(NSCompoundPredicate(andPredicateWithSubpredicates: conditions))
    }

    @MainActor func textIdentity(of snapshot: any XCUIElementSnapshot) -> NSPredicate {
        let fields: [(String, Any?, Bool)] = [
            ("identifier", snapshot.identifier, id != nil), ("label", snapshot.label, label != nil),
            ("value", snapshot.value, value != nil),
        ]
        return NSCompoundPredicate(andPredicateWithSubpredicates: fields.compactMap { key, actual, constrained in
            guard constrained, let actual else { return nil }
            return NSPredicate(format: "%K == %@", argumentArray: [key, actual])
        })
    }

    @MainActor func first(in app: XCUIApplication, defaultHittable: Bool? = nil) -> XCUIElement? {
        guard let matches = query(in: app) else { return nil }
        if let wanted = hittable ?? defaultHittable {
            return matches.allElementsBoundByIndex.first { $0.exists && $0.isHittable == wanted }
        }
        let element = matches.firstMatch
        return element.exists ? element : nil
    }

    @MainActor func probe(in app: XCUIApplication, observe: (Element) -> Void = { _ in }) -> ProbeResult {
        let elements = query(in: app, observe: observe)?.allElementsBoundByIndex.filter(\.exists) ?? []
        return ProbeResult(matcher: self, matched: elements.count, hittable: elements.count { $0.isHittable })
    }
}

@MainActor private func preorder(_ snapshot: any XCUIElementSnapshot) -> [any XCUIElementSnapshot] {
    [snapshot] + snapshot.children.flatMap(preorder)
}

private func flag(_ key: String, _ wanted: Bool) -> NSPredicate {
    NSPredicate(format: wanted ? "%K == YES" : "%K == NO", key)
}

@MainActor private struct Screen {
    let app: XCUIApplication
    let probes: [Matcher]
    let mask: [PixelRect]
    let output: Output

    func arrive(at identify: Identify, forbid: [Matcher]?, timeout: TimeInterval, name: String) throws -> Arrival {
        var firstForbidden: Element?
        func observe(_ root: Element) {
            if firstForbidden == nil, forbid?.contains(where: root.contains) == true {
                firstForbidden = root
            }
        }

        let reached = poll(timeout) {
            guard let root = tree(), holds(identify, in: root) else { return false }
            observe(root)
            return true
        }
        if reached {
            settle(observe: observe)
        }
        let snapshot = try capture(name, observe: reached ? observe : { _ in })
        var forbiddenTree: String?
        if let firstForbidden {
            let file = "trees/\(name)-forbidden.json"
            try output.write(Tree(root: firstForbidden, probes: []), to: file)
            forbiddenTree = file
        }
        return Arrival(outcome: reached ? .arrived : .timedOut, snapshot: snapshot, forbiddenTree: forbiddenTree)
    }

    func capture(_ name: String, observe: (Element) -> Void = { _ in }) throws -> Snapshot? {
        guard app.state == .runningForeground else { return nil }
        let shot = try stillScreenshot { try masking(app.screenshot().pngRepresentation, with: mask) }
        guard let root = tree(observe: observe) else { return nil }
        let snapshot = Snapshot(shot: "shots/\(name).png", tree: "trees/\(name).json", settled: shot.settled)
        let results = probes.map { $0.probe(in: app, observe: observe) }
        try output.write(Tree(root: root, probes: results), to: snapshot.tree)
        try output.write(shot.data, to: snapshot.shot)
        return snapshot
    }

    func wait(for target: Matcher, present: Bool) -> Tree? {
        var evidence: Tree?
        _ = poll(Timeout.step) {
            guard let root = tree() else { return false }
            let probe = target.hittable.map { _ in target.probe(in: app) }
            let matched = target.hittable.flatMap { probe?.matches($0) } ?? root.contains(target)
            guard matched == present else { return false }
            evidence = Tree(root: root, probes: probe.map { [$0] } ?? [])
            return true
        }
        return evidence
    }

    private func tree(observe: (Element) -> Void = { _ in }) -> Element? {
        guard let snapshot = try? app.snapshot() else { return nil }
        let root = Element(snapshot)
        observe(root)
        return root
    }

    private func holds(_ identify: Identify, in tree: Element) -> Bool {
        let present = { (matcher: Matcher) in
            guard let wanted = matcher.hittable else { return tree.contains(matcher) }
            return matcher.probe(in: app).matches(wanted)
        }
        return identify.all.allSatisfy(present) && (identify.any.isEmpty || identify.any.contains(where: present))
            && !identify.none.contains(where: present)
    }

    private func settle(observe: (Element) -> Void) {
        var previous = tree(observe: observe)
        _ = poll(Timeout.settle) {
            let next = tree(observe: observe)
            defer { previous = next }
            return next != nil && next == previous
        }
    }
}

private struct Output {
    let directory: URL

    init(directory: URL) throws {
        self.directory = directory
        for folder in ["shots", "trees"] {
            try FileManager.default.createDirectory(
                at: directory.appendingPathComponent(folder), withIntermediateDirectories: true
            )
        }
    }

    func write(_ value: some Encodable, to name: String) throws {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        try write(encoder.encode(value), to: name)
    }

    func write(_ data: Data, to name: String) throws {
        try data.write(to: directory.appendingPathComponent(name), options: .atomic)
    }
}

private struct RunnerFailure: Error, CustomStringConvertible {
    let description: String
}

@MainActor private struct Driver {
    let screen: Screen

    private var app: XCUIApplication {
        screen.app
    }

    func run(_ action: Action, recordWait: (Tree) -> Void) throws -> Tactic? {
        switch action {
        case let .tap(target):
            let (element, tactic) = try reachable(target)
            element.tap()
            return tactic
        case let .type(target, text):
            let (element, tactic) = try reachable(target)
            try focus(element, target)
            element.typeText(text)
            return tactic
        case let .swipe(direction, on):
            try swipe(on.map(existing) ?? app, direction)
            return nil
        case .back:
            back()
            return nil
        case let .wait(target, present, hasChecks):
            if hasChecks {
                if let evidence = screen.wait(for: target, present: present) {
                    recordWait(evidence)
                    return nil
                }
            } else if poll(Timeout.step, until: { (target.first(in: app) != nil) == present }) {
                return nil
            }
            throw RunnerFailure(description: "\(target) is still \(present ? "absent" : "present")")
        }
    }

    private func existing(_ target: Matcher) throws -> XCUIElement {
        guard let element = waitForElement(target) else {
            throw RunnerFailure(description: "no element matches \(target)")
        }
        return element
    }

    private func reachable(_ target: Matcher) throws -> (XCUIElement, Tactic?) {
        if let element = waitForElement(target), target.hittable != nil || element.isHittable {
            return (element, nil)
        }
        if target.hittable != false {
            let reacher = Reacher(app: app, target: target)
            for tactic in Tactic.allCases {
                if let element = reacher.reach(tactic) {
                    return (element, tactic)
                }
            }
            if target.query(in: app)?.firstMatch.exists == true {
                throw RunnerFailure(description: "\(target) exists but no reach tactic made it hittable")
            }
        }
        throw RunnerFailure(description: "no element matches \(target)")
    }

    private func waitForElement(_ target: Matcher) -> XCUIElement? {
        var element: XCUIElement?
        _ = poll(Timeout.element) {
            element = target.first(in: app)
            return element != nil
        }
        return element
    }

    private func focus(_ element: XCUIElement, _ target: Matcher) throws {
        let focused = NSPredicate(format: "hasKeyboardFocus == true")
        for _ in 0 ..< 3 {
            element.tap()
            if poll(2, until: { focused.evaluate(with: element) }) {
                return
            }
        }
        throw RunnerFailure(description: "\(target) did not take keyboard focus")
    }

    private func swipe(_ element: XCUIElement, _ direction: Direction) {
        switch direction {
        case .up: element.swipeUp()
        case .down: element.swipeDown()
        case .left: element.swipeLeft()
        case .right: element.swipeRight()
        }
    }

    private func back() {
        let button = app.navigationBars.buttons.element(boundBy: 0)
        if button.exists, button.isHittable {
            button.tap()
            return
        }
        let top = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.12))
        top.press(
            forDuration: 0.1,
            thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)),
            withVelocity: .fast,
            thenHoldForDuration: 0
        )
    }
}

@MainActor private struct Reacher {
    let app: XCUIApplication
    let target: Matcher

    private var hittable: XCUIElement? {
        target.first(in: app, defaultHittable: true)
    }

    func reach(_ tactic: Tactic) -> XCUIElement? {
        switch tactic {
        case .scroll:
            pan(attempts: 6, swallowed: 0) { root, chain in
                chain.dropLast().last { Element.scrollingRoles.contains($0.role) }.map {
                    Viewport(frame: root.visibleFrame(of: $0), rows: [], layout: $0.layout)
                }
            }
        case .menuPage:
            pan(attempts: 14, swallowed: 2) { root, _ in
                root.frontmostCollection.map { menu in
                    let frame = root.visibleFrame(of: menu)
                    return Viewport(frame: frame, rows: menu.enabledButtonRows(within: frame), layout: menu.layout)
                }
            }
        case .swipeUp:
            swipeUp()
        }
    }

    private func swipeUp() -> XCUIElement? {
        for _ in 0 ..< 4 {
            app.swipeUp()
            if let hittable {
                return hittable
            }
        }
        return nil
    }

    private func pan(
        attempts: Int, swallowed allowance: Int, in area: (Element, [Element]) -> Viewport?
    ) -> XCUIElement? {
        var swallowed = 0
        var previous: [CGFloat]?
        var searchingUpward = true
        for _ in 0 ..< attempts {
            if let hittable {
                return hittable
            }
            guard let snapshot = try? app.snapshot() else { return nil }
            let root = Element(snapshot)
            let chain = root.chain(to: { target.describes($0) }) ?? []
            guard let viewport = area(root, chain), viewport.frame.height > 88 else { return nil }
            let frame = chain.last?.frame.rect
            let position = frame.map { [$0.minY, $0.maxY] } ?? viewport.layout
            if position == previous {
                swallowed += 1
                if swallowed > allowance {
                    guard frame == nil, searchingUpward else { return nil }
                    (searchingUpward, swallowed) = (false, 0)
                }
            }
            previous = position
            let move = Self.move(toward: frame, searchingUpward: searchingUpward, in: viewport.frame)
            guard let (upward, deficit) = move, drag(upward: upward, deficit: deficit, in: viewport) else {
                return nil
            }
        }
        return hittable
    }

    private static func move(
        toward target: CGRect?, searchingUpward: Bool, in area: CGRect
    ) -> (upward: Bool, deficit: CGFloat)? {
        guard let target else { return (searchingUpward, area.height / 2) }
        if target.maxY > area.maxY {
            return (true, target.maxY - area.maxY)
        }
        if target.minY < area.minY {
            return (false, area.minY - target.minY)
        }
        return nil
    }

    private func drag(upward: Bool, deficit: CGFloat, in viewport: Viewport) -> Bool {
        let area = viewport.frame
        let preferred = upward ? area.maxY - area.height / 6 : area.minY + area.height / 6
        let starts = viewport.rows.isEmpty
            ? [preferred]
            : viewport.rows.filter { upward ? $0 > area.minY + 44 : $0 < area.maxY - 44 }
        guard let startY = starts.min(by: { abs($0 - preferred) < abs($1 - preferred) }) else { return false }
        let room = upward ? startY - area.minY : area.maxY - startY
        let distance = min(deficit + 24, area.height * 2 / 3, room)
        let origin = app.coordinate(withNormalizedOffset: .zero)
        let from = origin.withOffset(CGVector(dx: area.midX, dy: startY))
        let to = origin.withOffset(CGVector(dx: area.midX, dy: startY + (upward ? -distance : distance)))
        from.press(forDuration: 0.1, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 0.2)
        return true
    }
}

private struct Viewport {
    let frame: CGRect
    let rows: [CGFloat]
    let layout: [CGFloat]
}

private extension Element {
    static let scrollingRoles: Set = ["scrollView", "collectionView", "table", "outline", "textView", "webView"]

    var preorder: [Element] {
        [self] + children.flatMap(\.preorder)
    }

    var layout: [CGFloat] {
        preorder.map(\.frame.rect.minY)
    }

    var inputRegion: Element? {
        chain { $0.role == "keyboard" && !$0.frame.rect.isEmpty }?
            .first { !$0.frame.rect.isEmpty && $0.frame.rect.height < frame.rect.height }
    }

    func elements(outside region: Element?) -> [Element] {
        self == region ? [] : [self] + children.flatMap { $0.elements(outside: region) }
    }

    var frontmostCollection: Element? {
        elements(outside: inputRegion).last { $0.role == "collectionView" && !$0.frame.rect.isEmpty }
    }

    func visibleFrame(of element: Element) -> CGRect {
        let clipped = (chain { $0 == element } ?? [element]).map(\.frame.rect).filter { !$0.isEmpty }
            .reduce(frame.rect) { $0.intersection($1) }
        guard let top = inputRegion?.frame.rect.minY, top > clipped.minY else { return clipped }
        return clipped.intersection(CGRect(
            x: clipped.minX,
            y: clipped.minY,
            width: clipped.width,
            height: top - clipped.minY
        ))
    }

    func enabledButtonRows(within viewport: CGRect) -> [CGFloat] {
        preorder.map { ($0, $0.frame.rect) }
            .filter { element, frame in
                element.role == "button" && element.enabled && !frame.isEmpty
                    && viewport.contains(CGPoint(x: viewport.midX, y: frame.midY))
            }
            .map(\.1.midY)
    }
}

private enum Roles {
    private static let table: [(XCUIElement.ElementType, String)] = [
        (.other, "other"), (.application, "application"), (.group, "group"), (.window, "window"),
        (.sheet, "sheet"), (.drawer, "drawer"), (.alert, "alert"), (.dialog, "dialog"), (.button, "button"),
        (.radioButton, "radioButton"), (.radioGroup, "radioGroup"), (.checkBox, "checkBox"),
        (.disclosureTriangle, "disclosureTriangle"), (.popUpButton, "popUpButton"), (.comboBox, "comboBox"),
        (.menuButton, "menuButton"), (.toolbarButton, "toolbarButton"), (.popover, "popover"),
        (.keyboard, "keyboard"), (.key, "key"), (.navigationBar, "navigationBar"), (.tabBar, "tabBar"),
        (.tabGroup, "tabGroup"), (.toolbar, "toolbar"), (.statusBar, "statusBar"), (.table, "table"),
        (.tableRow, "tableRow"), (.tableColumn, "tableColumn"), (.outline, "outline"), (.outlineRow, "outlineRow"),
        (.browser, "browser"), (.collectionView, "collectionView"), (.slider, "slider"),
        (.pageIndicator, "pageIndicator"), (.progressIndicator, "progressIndicator"),
        (.activityIndicator, "activityIndicator"), (.segmentedControl, "segmentedControl"), (.picker, "picker"),
        (.pickerWheel, "pickerWheel"), (.switch, "switch"), (.toggle, "toggle"), (.link, "link"),
        (.image, "image"), (.icon, "icon"), (.searchField, "searchField"), (.scrollView, "scrollView"),
        (.scrollBar, "scrollBar"), (.staticText, "staticText"), (.textField, "textField"),
        (.secureTextField, "secureTextField"), (.datePicker, "datePicker"), (.textView, "textView"),
        (.menu, "menu"), (.menuItem, "menuItem"), (.menuBar, "menuBar"), (.menuBarItem, "menuBarItem"),
        (.map, "map"), (.webView, "webView"), (.incrementArrow, "incrementArrow"),
        (.decrementArrow, "decrementArrow"), (.timeline, "timeline"), (.ratingIndicator, "ratingIndicator"),
        (.valueIndicator, "valueIndicator"), (.splitGroup, "splitGroup"), (.splitter, "splitter"),
        (.relevanceIndicator, "relevanceIndicator"), (.colorWell, "colorWell"), (.helpTag, "helpTag"),
        (.matte, "matte"), (.dockItem, "dockItem"), (.ruler, "ruler"), (.rulerMarker, "rulerMarker"),
        (.grid, "grid"), (.levelIndicator, "levelIndicator"), (.cell, "cell"), (.layoutArea, "layoutArea"),
        (.layoutItem, "layoutItem"), (.handle, "handle"), (.stepper, "stepper"), (.tab, "tab"),
        (.touchBar, "touchBar"), (.statusItem, "statusItem"),
    ]
    private static let names = Dictionary(uniqueKeysWithValues: table.map { ($0.0.rawValue, $0.1) })
    private static let types = Dictionary(uniqueKeysWithValues: table.map { ($0.1, $0.0) })

    static func name(of type: XCUIElement.ElementType) -> String {
        names[type.rawValue] ?? "other"
    }

    static func type(named name: String) -> XCUIElement.ElementType? {
        types[name]
    }
}
