import Foundation
import Testing

@testable import GroveCore

extension Core {
    /// Waits for the captures being sent.
    fileprivate func settled() async {
        while captures.contains(where: { $0.state == .sending }) {
            try? await Task.sleep(for: .milliseconds(1))
        }
    }
}

final class FakeTools: Tools, @unchecked Sendable {
    private let lock = NSLock()
    private var _graphs: [Graph] = []
    private var _failure: String?
    private var _graphsFailure: String?
    private var _service: Bool? = true
    private var _serviceAsked = 0
    private var _captured: [(root: String, text: String)] = []
    private var _files: [(root: String, path: String, note: String?)] = []
    private var _standings: [String: Standing] = [:]
    private var _standingFailures: [String: String] = [:]
    private var _asked: [String] = []

    var graphs: [Graph] {
        get { lock.withLock { _graphs } }
        set { lock.withLock { _graphs = newValue } }
    }
    /// When set, `capture` throws this.
    var failure: String? {
        get { lock.withLock { _failure } }
        set { lock.withLock { _failure = newValue } }
    }
    var captured: [(root: String, text: String)] { lock.withLock { _captured } }
    var capturedFiles: [(root: String, path: String, note: String?)] { lock.withLock { _files } }

    /// When set, `graphs()` throws this.
    var graphsFailure: String? {
        get { lock.withLock { _graphsFailure } }
        set { lock.withLock { _graphsFailure = newValue } }
    }
    /// What `serviceRunning()` answers; nil makes it throw.
    var service: Bool? {
        get { lock.withLock { _service } }
        set { lock.withLock { _service = newValue } }
    }
    /// How many times `serviceRunning()` was asked.
    var serviceAsked: Int { lock.withLock { _serviceAsked } }

    func graphs() async throws -> [Graph] {
        if let why = graphsFailure { throw ToolError(why) }
        return graphs
    }

    func serviceRunning() async throws -> Bool {
        let answer = lock.withLock {
            _serviceAsked += 1
            return _service
        }
        guard let answer else { throw ToolError("unknown subcommand") }
        return answer
    }

    /// The roots `standing` was asked for, in order.
    var asked: [String] { lock.withLock { _asked } }

    func setStanding(_ root: String, _ standing: Standing) {
        lock.withLock {
            _standings[root] = standing
            _standingFailures[root] = nil
        }
    }

    func failStanding(_ root: String, _ why: String) {
        lock.withLock { _standingFailures[root] = why }
    }

    func standing(root: String) async throws -> Standing {
        let (standing, failure) = lock.withLock {
            _asked.append(root)
            return (_standings[root] ?? Standing(destination: .onThisMac), _standingFailures[root])
        }
        if let failure { throw ToolError(failure) }
        return standing
    }

    func capture(root: String, text: String) async throws {
        if let failure { throw ToolError(failure) }
        lock.withLock { _captured.append((root, text)) }
    }

    func captureFile(root: String, path: String, note: String?) async throws {
        if let failure { throw ToolError(failure) }
        lock.withLock { _files.append((root, path, note)) }
    }
}

let life = Graph(name: "Life", root: "/g/Life", usable: true)
let papers = Graph(name: "Papers", root: "/g/Papers", usable: true)
let broken = Graph(name: "Broken", root: "/g/Broken", usable: false)

func folder() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("Grove-\(UUID().uuidString)")
}

@MainActor
@Suite struct CoreTests {
    func make(_ tools: FakeTools, _ dir: URL) -> Core {
        Core(tools: tools, folder: dir)
    }

    /// Sends what is in the bar while `grove` fails, as it does until it is told otherwise.
    func failToSend(_ core: Core, _ tools: FakeTools) async {
        tools.failure = "no space"
        #expect(core.send())
        await core.settled()
    }

    /// Sends the first capture again, to a `grove` that works.
    func retry(_ core: Core, _ tools: FakeTools) async {
        tools.failure = nil
        core.retry(id: core.captures[0].id)
        await core.settled()
    }

    @Test func aGraphIsGoneOverOnAPageNamedForIt() {
        #expect(life.reviewPath == "/g/Life")
        #expect(Graph(name: "Mein Büro #1", root: "/g", usable: true).reviewPath == "/g/Mein%20B%C3%BCro%20%231")
    }

    @Test func sendingStoresThenDeletes() async throws {
        let tools = FakeTools()
        tools.graphs = [life]
        let dir = folder()
        let core = make(tools, dir)
        await core.refresh()
        await core.nextGraph()
        core.setText("belt jig")
        #expect(core.send())
        #expect(core.draft.text == "")
        #expect(core.draft.graph == "/g/Life")
        #expect(core.captures.count == 1)
        #expect(core.captures[0].state == .sending)
        #expect(Store(folder: dir).loadCaptures().count == 1)
        await core.settled()
        #expect(core.captures.isEmpty)
        #expect(Store(folder: dir).loadCaptures().isEmpty)
        #expect(tools.captured.map(\.root) == ["/g/Life"])
        #expect(tools.captured.map(\.text) == ["belt jig"])
    }

    @Test func nothingIsMissingWhenAllIsWell() async {
        let tools = FakeTools()
        tools.graphs = [life]
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.missing.isEmpty)
    }

    @Test func graphsFailingIsSaidWholeAndNoServiceCheck() async {
        let tools = FakeTools()
        tools.graphsFailure = "grove: bad config\nmore\n"
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.missing == ["grove: bad config\nmore"])
        #expect(core.cannotWork)
        #expect(tools.serviceAsked == 0)
    }

    @Test func noGraphIsNamed() async {
        let core = make(FakeTools(), folder())
        await core.refresh()
        #expect(core.missing.count == 1)
        #expect(core.missing[0].hasPrefix("No graph is named in ~/.config/typed-graph/config.toml"))
        #expect(core.cannotWork)
    }

    @Test func anUnusableGraphIsNamedWithItsProblem() async {
        let tools = FakeTools()
        tools.graphs = [life, broken, Graph(name: "Gone", root: "/g/Gone", usable: false, problem: "no graph.toml")]
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.missing == ["Broken can't be used", "Gone can't be used: no graph.toml"])
        #expect(!core.cannotWork)
    }

    @Test func aServiceThatIsOffIsMissing() async {
        let tools = FakeTools()
        tools.graphs = [life]
        tools.service = false
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.missing == ["The service isn't running, so captures wait in the inbox: run grove serve on."])
        tools.service = true
        await core.refresh()
        #expect(core.missing.isEmpty)
    }

    @Test func aFailingStatusAsksForANewerGrove() async {
        let tools = FakeTools()
        tools.graphs = [life]
        tools.service = nil
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.missing.count == 1)
        #expect(core.missing.first?.hasPrefix("grove can't say whether the service runs") == true)
        #expect(!core.cannotWork)
    }

    @Test func theServiceIsNotAskedWhenNoGraphIsUsable() async {
        let tools = FakeTools()
        tools.graphs = [broken]
        tools.service = false
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.missing == ["Broken can't be used"])
        #expect(tools.serviceAsked == 0)
    }

    @Test func whatArrivesAfterAClearIsThrownAway() async throws {
        let core = make(FakeTools(), folder())
        let mark = core.beginPending()
        #expect(!core.send())
        core.clear()
        #expect(core.pending.isEmpty)
        #expect(!core.endPending(mark))
        let other = core.beginPending()
        #expect(core.endPending(other))
    }

    @Test func failedIsKeptThenRetried() async throws {
        let tools = FakeTools()
        tools.graphs = [life]
        tools.failure = "no space"
        let core = make(tools, folder())
        await core.refresh()
        await core.nextGraph()
        core.setText("idea")
        #expect(core.send())
        await core.settled()
        #expect(core.captures.count == 1)
        #expect(core.captures[0].state == .failed)
        #expect(core.captures[0].why == "no space")
        #expect(core.failedCaptures.count == 1)
        await retry(core, tools)
        #expect(core.captures.isEmpty)
        #expect(tools.captured.map(\.text) == ["idea"])
    }

    @Test func nothingToSendOrNowhere() async throws {
        let tools = FakeTools()
        tools.graphs = [life]
        let dir = folder()
        let core = make(tools, dir)
        await core.refresh()
        core.setText("no graph")
        #expect(!core.send())
        #expect(core.asksForGraph)
        await core.nextGraph()
        #expect(!core.asksForGraph)
        core.setText("  \n ")
        #expect(!core.send())
        core.setText("")
        #expect(!core.send())
        await core.settled()
        #expect(core.captures.isEmpty)
        #expect(Store(folder: dir).loadCaptures().isEmpty)
        #expect(tools.captured.isEmpty)
    }

    @Test func sendingCapturesAreSentAgainAtLaunch() async throws {
        let dir = folder()
        Store(folder: dir).saveCaptures([
            Capture(text: "left", graphRoot: "/g/Life"),
            Capture(text: "stuck", graphRoot: "/g/Life", state: .failed, why: "x"),
        ])
        let tools = FakeTools()
        let core = make(tools, dir)
        core.resumeAtLaunch()
        await core.settled()
        #expect(tools.captured.map(\.text) == ["left"])
        #expect(core.captures.map(\.text) == ["stuck"])
    }

    @Test func draftSurvives() async throws {
        let tools = FakeTools()
        tools.graphs = [life, papers]
        let dir = folder()
        let first = make(tools, dir)
        await first.refresh()
        await first.nextGraph()
        first.setText("half a thought")
        let second = make(tools, dir)
        #expect(second.draft == Draft(text: "half a thought", graph: "/g/Life"))
    }

    @Test func tabGoesOverUsableGraphs() async throws {
        let tools = FakeTools()
        tools.graphs = [life, broken, papers]
        let core = make(tools, folder())
        await core.refresh()
        await core.nextGraph()
        #expect(core.draft.graph == "/g/Life")
        await core.nextGraph()
        #expect(core.draft.graph == "/g/Papers")
        await core.nextGraph()
        #expect(core.draft.graph == "/g/Life")
        #expect(core.graphName == "Life")
    }

    @Test func graphThatIsGoneOrUnusableBecomesNone() async throws {
        let tools = FakeTools()
        tools.graphs = [life, papers]
        let core = make(tools, folder())
        await core.refresh()
        await core.nextGraph()
        tools.graphs = [papers]
        await core.refresh()
        #expect(core.draft.graph == nil)
        await core.nextGraph()
        #expect(core.draft.graph == "/g/Papers")
        tools.graphs = [Graph(name: "Papers", root: "/g/Papers", usable: false)]
        await core.refresh()
        #expect(core.draft.graph == nil)
    }

    @Test func destinationText() {
        #expect(Destination.goesTo("claude").text == "goes to claude")
        #expect(Destination.onThisMac.text == "stays on this Mac")
        #expect(Destination.nothingSent.text == "nothing is sent")
    }

    @Test func brokenFilesAreHandled() throws {
        let dir = folder()
        _ = Store(folder: dir)
        try Data("{".utf8).write(to: dir.appendingPathComponent("captures.json"))
        try Data("{".utf8).write(to: dir.appendingPathComponent("draft.json"))
        let core = make(FakeTools(), dir)
        #expect(core.captures.isEmpty)
        #expect(core.draft == Draft())
        let names = try FileManager.default.contentsOfDirectory(atPath: dir.path)
        #expect(names.contains { $0.hasPrefix("captures.broken-") && $0.hasSuffix(".json") })
        #expect(!names.contains("captures.json"))
    }

    // MARK: items

    /// A folder with a file `name` holding `text`, outside Grove's folder.
    func source(_ name: String, _ text: String = "x") throws -> URL {
        let dir = folder()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let url = dir.appendingPathComponent(name)
        try Data(text.utf8).write(to: url)
        return url
    }

    func ready(_ tools: FakeTools, _ dir: URL) async -> Core {
        tools.graphs = [life]
        let core = make(tools, dir)
        await core.refresh()
        await core.nextGraph()
        return core
    }

    /// The same with the file `a` in the bar, and the id of its item.
    func readyWithAFile(_ tools: FakeTools, _ dir: URL) async throws -> (core: Core, id: UUID) {
        let core = await ready(tools, dir)
        await core.addFiles([try source("a")]).value
        return (core, core.draft.items[0].id)
    }

    func exists(_ dir: URL, _ relative: String) -> Bool {
        FileManager.default.fileExists(atPath: dir.appendingPathComponent(relative).path)
    }

    @Test func textThenFileIsOneCaptureWithANote() async throws {
        let tools = FakeTools()
        let dir = folder()
        let core = await ready(tools, dir)
        core.setText("  for the belt jig \n")
        await core.addFiles([try source("a.pdf")]).value
        #expect(core.send())
        #expect(core.draft.items.isEmpty)
        #expect(core.draft.text == "")
        await core.settled()
        #expect(tools.captured.isEmpty)
        #expect(tools.capturedFiles.count == 1)
        #expect(tools.capturedFiles[0].note == "for the belt jig")
        #expect(tools.capturedFiles[0].root == "/g/Life")
        #expect(URL(fileURLWithPath: tools.capturedFiles[0].path).lastPathComponent == "a.pdf")
        #expect(tools.capturedFiles[0].path.hasPrefix(dir.path + "/items/"))
    }

    @Test func theCopyIsSentWhenTheOriginalIsGone() async throws {
        let tools = FakeTools()
        tools.failure = "later"
        let dir = folder()
        let core = await ready(tools, dir)
        let original = try source("a.txt", "kept")
        await core.addFiles([original]).value
        #expect(FileManager.default.fileExists(atPath: original.path))
        try FileManager.default.removeItem(at: original)
        #expect(core.send())
        await core.settled()
        let path = try #require(core.captures.first?.item)
        #expect(try String(contentsOf: dir.appendingPathComponent(path), encoding: .utf8) == "kept")
        await retry(core, tools)
        #expect(tools.capturedFiles.count == 1)
        #expect(!exists(dir, path))
    }

    @Test func manyItemsAreManyCaptures() async throws {
        let tools = FakeTools()
        let dir = folder()
        let core = await ready(tools, dir)
        let box = folder().appendingPathComponent("Box")
        try FileManager.default.createDirectory(at: box, withIntermediateDirectories: true)
        try Data("1".utf8).write(to: box.appendingPathComponent("one"))
        try Data("2".utf8).write(to: box.appendingPathComponent("two"))
        await core.addFiles([try source("a"), try source("b"), try source("c"), box]).value
        #expect(core.draft.items.count == 4)
        core.setText("together")
        #expect(core.send())
        await core.settled()
        #expect(tools.capturedFiles.count == 4)
        #expect(tools.capturedFiles.allSatisfy { $0.note == "together" })
        #expect(
            tools.capturedFiles.map { URL(fileURLWithPath: $0.path).lastPathComponent }.sorted()
                == ["Box", "a", "b", "c"])
    }

    @Test func successDeletesTheItemAndFailureKeepsIt() async throws {
        let tools = FakeTools()
        let dir = folder()
        let (core, id) = try await readyWithAFile(tools, dir)
        let relative = "items/\(id.uuidString)/a"
        #expect(exists(dir, relative))
        await failToSend(core, tools)
        #expect(core.captures.count == 1)
        #expect(core.captures[0].state == .failed)
        #expect(core.captures[0].item == relative)
        #expect(exists(dir, relative))
        await retry(core, tools)
        #expect(core.captures.isEmpty)
        #expect(tools.capturedFiles.count == 1)
        #expect(!exists(dir, "items/\(id.uuidString)"))
    }

    @Test func sendingItemsAreSentAgainByANewCore() async throws {
        let tools = FakeTools()
        let dir = folder()
        let first = await ready(tools, dir)
        await first.addFiles([try source("a"), try source("b")]).value
        first.setText("note")
        // Left `sending`, as when the app ended before `grove` answered.
        tools.failure = "down"
        #expect(first.send())
        await first.settled()
        var saved = Store(folder: dir).loadCaptures()
        for i in saved.indices { saved[i].state = .sending }
        Store(folder: dir).saveCaptures(saved)
        tools.failure = nil
        let second = make(tools, dir)
        second.resumeAtLaunch()
        await second.settled()
        #expect(tools.capturedFiles.count == 2)
        #expect(tools.capturedFiles.allSatisfy { $0.note == "note" })
        #expect(second.captures.isEmpty)
        let left = try FileManager.default.contentsOfDirectory(atPath: dir.appendingPathComponent("items").path)
        #expect(left.isEmpty)
    }

    @Test func clearAndRemoveDropItems() async throws {
        let dir = folder()
        let core = await ready(FakeTools(), dir)
        await core.addFiles([try source("a"), try source("b"), try source("c")]).value
        let ids = core.draft.items.map(\.id)
        core.removeItem(id: ids[0])
        #expect(core.draft.items.map(\.id) == [ids[1], ids[2]])
        #expect(!exists(dir, "items/\(ids[0].uuidString)"))
        #expect(exists(dir, "items/\(ids[1].uuidString)"))
        core.setText("words")
        core.clear()
        #expect(core.draft.items.isEmpty)
        #expect(core.draft.text == "")
        #expect(core.draft.graph == "/g/Life")
        #expect(!exists(dir, "items/\(ids[1].uuidString)"))
        #expect(!exists(dir, "items/\(ids[2].uuidString)"))
        #expect(make(FakeTools(), dir).draft.items.isEmpty)
    }

    @Test func draftLoadsWithoutMissingItemsOrWithoutItems() async throws {
        let dir = folder()
        let first = await ready(FakeTools(), dir)
        await first.addFiles([try source("a"), try source("b")]).value
        let gone = try #require(first.draft.items.first { $0.name == "a" })
        try FileManager.default.removeItem(at: dir.appendingPathComponent("items/\(gone.id.uuidString)"))
        let second = make(FakeTools(), dir)
        #expect(second.draft.items.map(\.name) == ["b"])
        #expect(Store(folder: dir).loadDraft().items.map(\.name) == ["b"])

        let old = folder()
        _ = Store(folder: old)
        try Data(#"{"text":"half","graph":"/g/Life"}"#.utf8).write(to: old.appendingPathComponent("draft.json"))
        #expect(make(FakeTools(), old).draft == Draft(text: "half", graph: "/g/Life"))
        try Data(#"[{"id":"\#(UUID().uuidString)","text":"t","graphRoot":"/g/Life","state":"sending"}]"#.utf8)
            .write(to: old.appendingPathComponent("captures.json"))
        #expect(make(FakeTools(), old).captures.first?.item == nil)
    }

    @Test func pictureIsNamedByTheTime() async throws {
        var parts = DateComponents()
        parts.year = 2026
        parts.month = 12
        parts.day = 20
        parts.hour = 14
        parts.minute = 32
        let date = Calendar.current.date(from: parts)!
        let dir = folder()
        let core = Core(tools: FakeTools(), folder: dir, now: { date })
        core.addPicture(Data([1, 2, 3]))
        let item = try #require(core.draft.items.first)
        #expect(item.name == "Picture 2026-12-20 14.32.png")
        #expect(try Data(contentsOf: dir.appendingPathComponent("items/\(item.id.uuidString)/\(item.name)")) == Data([1, 2, 3]))
    }

    @Test func itemsOnlySendWithoutANote() async throws {
        let tools = FakeTools()
        let core = await ready(tools, folder())
        await core.addFiles([try source("a")]).value
        core.setText("  \n")
        #expect(core.send())
        await core.settled()
        #expect(tools.capturedFiles.map(\.note) == [nil])
    }

    @Test func whitespaceWithoutItemsSendsNothing() async throws {
        let tools = FakeTools()
        let core = await ready(tools, folder())
        core.setText(" \n ")
        #expect(!core.send())
        await core.settled()
        #expect(tools.captured.isEmpty)
        #expect(tools.capturedFiles.isEmpty)
    }

    @Test func itemsWithoutAGraphAsk() async throws {
        let core = make(FakeTools(), folder())
        await core.addFiles([try source("a")]).value
        #expect(!core.send())
        #expect(core.asksForGraph)
        #expect(core.draft.items.count == 1)
    }

    @Test func aFileThatCantBeCopiedIsSkipped() async throws {
        let core = make(FakeTools(), folder())
        await core.addFiles([URL(fileURLWithPath: "/no/such/file"), try source("a")]).value
        #expect(core.draft.items.map(\.name) == ["a"])
    }

    @Test func sendIsRefusedWhilePending() async throws {
        let tools = FakeTools()
        let core = await ready(tools, folder())
        core.setText("note")
        let mark = core.beginPending()
        #expect(core.pending.count == 1)
        #expect(!core.send())
        #expect(core.draft.text == "note")
        let copying = core.addFiles([try source("a")])
        #expect(core.pending.count == 2)
        #expect(!core.send())
        core.endPending(mark)
        await copying.value
        #expect(core.pending.isEmpty)
        #expect(core.draft.items.map(\.name) == ["a"])
        #expect(core.send())
        await core.settled()
        #expect(tools.capturedFiles.count == 1)
    }

    @Test func aFailedCopyRemovesItsPending() async throws {
        let core = make(FakeTools(), folder())
        let copying = core.addFiles([URL(fileURLWithPath: "/no/such/file")])
        await copying.value
        #expect(core.pending.isEmpty)
        #expect(core.draft.items.isEmpty)
    }

    @Test func aCopyThatFinishesAfterClearIsThrownAway() async throws {
        let dir = folder()
        let core = make(FakeTools(), dir)
        let copying = core.addFiles([try source("a")])
        core.clear()
        await copying.value
        #expect(core.draft.items.isEmpty)
        let items = dir.appendingPathComponent("items")
        let left = (try? FileManager.default.contentsOfDirectory(atPath: items.path)) ?? []
        #expect(left.isEmpty)
    }

    @Test func aPhotoKeepsItsFormat() async throws {
        let core = make(FakeTools(), folder())
        core.addPicture(Data([1]), extension: "jpg")
        core.addPicture(Data([2]), extension: "heic")
        let names = core.draft.items.map(\.name)
        #expect(names[0].hasPrefix("Picture ") && names[0].hasSuffix(".jpg"))
        #expect(names[1].hasSuffix(".heic"))
    }

    func fail(_ tools: FakeTools, _ dir: URL, _ text: String) async -> Core {
        let core = await ready(tools, dir)
        tools.failure = "no space"
        core.setText(text)
        #expect(core.send())
        await core.settled()
        tools.failure = nil
        return core
    }

    @Test func attentionCountsWhatThereIsToGoOverAndFailedCaptures() async throws {
        let tools = FakeTools()
        tools.graphs = [life, papers, broken]
        let busy = Standing(destination: .onThisMac, waiting: 5, unsure: 1, failed: 2, suggested: 3)
        tools.setStanding("/g/Life", busy)
        tools.setStanding("/g/Papers", Standing(destination: .nothingSent, suggested: 1))
        tools.setStanding("/g/Broken", Standing(destination: .nothingSent, suggested: 9))
        let core = make(tools, folder())
        await core.refresh()
        #expect(core.standing(of: "/g/Papers") == nil)
        await core.refreshCounts()
        #expect(core.attention == 7)
        #expect(!tools.asked.contains("/g/Broken"))
        #expect(core.standing(of: "/g/Life") == .success(busy))
        await core.nextGraph()
        core.setText("lost")
        await failToSend(core, tools)
        #expect(core.attention == 8)
    }

    @Test func aFailingStatusIsCantTellAndNotCounted() async throws {
        let tools = FakeTools()
        tools.graphs = [life, papers]
        tools.setStanding("/g/Life", Standing(destination: .onThisMac, suggested: 2))
        tools.setStanding("/g/Papers", Standing(destination: .onThisMac, suggested: 1))
        let core = make(tools, folder())
        await core.refresh()
        await core.refreshCounts()
        #expect(core.attention == 3)
        tools.failStanding("/g/Life", "boom\nmore")
        await core.refreshCounts()
        #expect(core.standing(of: "/g/Life") == .failure(ToolError("boom\nmore")))
        #expect(core.attention == 1)
    }

    @Test func destinationComesFromTheStanding() async throws {
        let tools = FakeTools()
        tools.graphs = [life]
        tools.setStanding("/g/Life", Standing(destination: .goesTo("claude")))
        let core = await ready(tools, folder())
        #expect(core.destination == .goesTo("claude"))
        tools.failStanding("/g/Life", "boom\nmore")
        await core.refresh()
        #expect(core.destination == .unknown("boom"))
    }

    @Test func whatStaysOnAnotherComputerIsNotSaidToStayHere() async throws {
        let tools = FakeTools()
        tools.graphs = [Graph(name: "Life", root: "home:Life", usable: true, server: "home", remoteName: "Life")]
        tools.setStanding("home:Life", Standing(destination: .onThisMac))
        let core = make(tools, folder())
        await core.refresh()
        await core.nextGraph()
        #expect(core.destination == .staysOn("home"))
        #expect(core.destination?.text == "stays on home")
    }

    @Test func aGraphThatIsGoneIsForgotten() async throws {
        let tools = FakeTools()
        tools.graphs = [life, papers]
        let core = make(tools, folder())
        await core.refresh()
        await core.refreshCounts()
        #expect(core.standing(of: "/g/Papers") != nil)
        tools.graphs = [life]
        await core.refresh()
        await core.refreshCounts()
        #expect(core.standing(of: "/g/Papers") == nil)
    }

    @Test func retryingSendsOnlyThatCapture() async throws {
        let tools = FakeTools()
        let core = await fail(tools, folder(), "one")
        core.setText("two")
        await failToSend(core, tools)
        tools.failure = nil
        let first = core.captures[0].id
        core.retry(id: first)
        #expect(core.captures[0].state == .sending)
        #expect(core.captures[0].why == nil)
        await core.settled()
        #expect(tools.captured.map(\.text) == ["one"])
        #expect(core.captures.map(\.text) == ["two"])
        core.retry(id: first)
        await core.settled()
        #expect(tools.captured.count == 1)
    }

    @Test func putInTheBarBringsBackAnItemWithItsBytes() async throws {
        let tools = FakeTools()
        let dir = folder()
        let core = await ready(tools, dir)
        await core.addFiles([try source("a", "bytes")]).value
        let item = core.draft.items[0]
        core.setText("the jig")
        await failToSend(core, tools)
        #expect(core.draft.items.isEmpty)
        core.setText("typing")
        core.putInBar(id: core.captures[0].id)
        #expect(core.captures.isEmpty)
        #expect(Store(folder: dir).loadCaptures().isEmpty)
        #expect(core.draft.items == [item])
        #expect(core.draft.text == "typing\n\nthe jig")
        #expect(core.draft.graph == "/g/Life")
        let bytes = dir.appendingPathComponent("items/\(item.id.uuidString)/a")
        #expect(try String(contentsOf: bytes, encoding: .utf8) == "bytes")
        #expect(Store(folder: dir).loadDraft() == core.draft)
    }

    @Test func putInTheBarBringsBackAThought() async throws {
        let tools = FakeTools()
        let core = await fail(tools, folder(), "belt jig")
        core.putInBar(id: core.captures[0].id)
        #expect(core.captures.isEmpty)
        #expect(core.draft.text == "belt jig")
        #expect(core.draft.items.isEmpty)
    }

    @Test func aSharedNoteComesBackOnce() async throws {
        let tools = FakeTools()
        let core = await ready(tools, folder())
        await core.addFiles([try source("a"), try source("b")]).value
        core.setText("the mask")
        await failToSend(core, tools)
        for capture in core.captures { core.putInBar(id: capture.id) }
        #expect(core.draft.items.count == 2)
        #expect(core.draft.text == "the mask")
    }

    @Test func throwingAwayDropsTheCaptureAndItsItem() async throws {
        let tools = FakeTools()
        let dir = folder()
        let (core, id) = try await readyWithAFile(tools, dir)
        await failToSend(core, tools)
        #expect(exists(dir, "items/\(id.uuidString)/a"))
        core.throwAway(id: core.captures[0].id)
        #expect(core.captures.isEmpty)
        #expect(Store(folder: dir).loadCaptures().isEmpty)
        #expect(!exists(dir, "items/\(id.uuidString)"))
    }

    @Test func titles() {
        #expect(Capture(text: "", item: "items/x/a b.pdf", graphRoot: "r").title == "a b.pdf")
        #expect(Capture(text: "belt jig\nmore", graphRoot: "r").title == "belt jig")
        let long = String(repeating: "x", count: 50)
        #expect(Capture(text: long, graphRoot: "r").title == String(repeating: "x", count: 40) + "…")
        let exact = String(repeating: "y", count: 40)
        #expect(Capture(text: exact, graphRoot: "r").title == exact)
        #expect(Capture(text: "", graphRoot: "r").title == "a thought")
    }
}
