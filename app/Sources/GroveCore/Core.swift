import Foundation

/// The draft, the graphs and the captures, and the rules between them.
@MainActor
public final class Core {
    public private(set) var draft: Draft
    public private(set) var graphs: [Graph] = []
    public private(set) var captures: [Capture]
    /// Set when Enter found no graph; cleared by choosing one.
    public private(set) var asksForGraph = false
    /// What stops Grove from working, each as a sentence with what puts it right; read by `refresh`.
    public private(set) var missing: [String] = []
    /// Set when `grove` or the configuration fails, or names no graph: nothing can be captured.
    public private(set) var cannotWork = false
    public var onChange: (() -> Void)?

    private let tools: Tools
    private let store: Store
    private let folder: URL
    private let now: () -> Date
    private var standings: [String: Result<Standing, ToolError>] = [:]
    private var deliveries: [Task<Void, Never>] = []

    public init(tools: Tools, folder: URL, now: @escaping () -> Date = Date.init) {
        self.tools = tools
        self.folder = folder
        self.now = now
        store = Store(folder: folder)
        draft = store.loadDraft()
        captures = store.loadCaptures()
        let kept = draft.items.filter { FileManager.default.fileExists(atPath: itemURL($0).path) }
        if kept.count != draft.items.count {
            draft.items = kept
            store.saveDraft(draft)
        }
        // What was being received when the app ended is no use.
        try? FileManager.default.removeItem(at: receiving)
    }

    private var receiving: URL { folder.appendingPathComponent("receiving") }

    private func itemURL(_ item: Item) -> URL {
        folder.appendingPathComponent("items/\(item.id.uuidString)/\(item.name)")
    }

    private func itemFolder(_ id: UUID) -> URL {
        folder.appendingPathComponent("items/\(id.uuidString)")
    }

    /// A new empty folder inside Grove's folder, for files a drag promises; delete it once they are added.
    public func receivingFolder() -> URL? {
        let url = receiving.appendingPathComponent(UUID().uuidString)
        do {
            try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            return url
        } catch {
            return nil
        }
    }

    /// Something being copied or received, shown until it is an item. Not saved.
    public struct Pending: Sendable, Equatable, Identifiable {
        public var id: UUID
        public var name: String
    }

    public private(set) var pending: [Pending] = []
    /// Bumped by `clear`, so a copy that finishes after it is thrown away.
    private var generation = 0

    /// Marks something as arriving, for a source that is slow to hand it over; end it with `endPending`.
    public func beginPending(_ name: String = "receiving…") -> UUID {
        let id = UUID()
        pending.append(Pending(id: id, name: name))
        onChange?()
        return id
    }

    /// Whether it was still pending: `clear` drops what is pending, and what arrives after it is thrown away.
    @discardableResult
    public func endPending(_ id: UUID) -> Bool {
        let was = pending.contains { $0.id == id }
        pending.removeAll { $0.id == id }
        onChange?()
        return was
    }

    /// Copies files and folders into the draft, off the main actor; each shows as pending until copied, and
    /// the originals stay. One that can't be copied just goes. The task ends when all are done.
    @discardableResult
    public func addFiles(_ urls: [URL]) -> Task<Void, Never> {
        let folder = folder
        let started = generation
        var tasks: [Task<Void, Never>] = []
        for url in urls {
            let item = Item(name: url.lastPathComponent)
            let mark = beginPending("\(item.name)…")
            tasks.append(
                Task {
                    let copied = await Task.detached {
                        Self.copy(url, to: folder, as: item)
                    }.value
                    endPending(mark)
                    if copied, started == generation {
                        draft.items.append(item)
                        itemsChanged()
                    } else if copied {
                        try? FileManager.default.removeItem(at: itemFolder(item.id))
                    }
                })
        }
        let all = tasks
        return Task { for task in all { await task.value } }
    }

    private nonisolated static func copy(_ url: URL, to folder: URL, as item: Item) -> Bool {
        let dir = folder.appendingPathComponent("items/\(item.id.uuidString)")
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: url, to: dir.appendingPathComponent(item.name))
            return true
        } catch {
            try? FileManager.default.removeItem(at: dir)
            return false
        }
    }

    /// Adds picture data as `Picture yyyy-MM-dd HH.mm.<extension>`; the bytes are kept as they are.
    public func addPicture(_ data: Data, extension ext: String = "png") {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy-MM-dd HH.mm"
        let item = Item(name: "Picture \(format.string(from: now())).\(ext)")
        do {
            try FileManager.default.createDirectory(at: itemFolder(item.id), withIntermediateDirectories: true)
            try data.write(to: itemURL(item))
        } catch {
            try? FileManager.default.removeItem(at: itemFolder(item.id))
            return
        }
        draft.items.append(item)
        itemsChanged()
    }

    public func removeItem(id: UUID) {
        guard draft.items.contains(where: { $0.id == id }) else { return }
        draft.items.removeAll { $0.id == id }
        try? FileManager.default.removeItem(at: itemFolder(id))
        itemsChanged()
    }

    private func itemsChanged() {
        store.saveDraft(draft)
        onChange?()
    }

    /// The draft's graph, by name; its folder's name until the graphs are listed.
    public var graphName: String? {
        draft.graph.map(name(of:))
    }

    private func name(of root: String) -> String {
        graphs.first { $0.root == root }?.name ?? URL(fileURLWithPath: root).lastPathComponent
    }

    public var destination: Destination? {
        let server = graphs.first { $0.root == draft.graph }?.server
        return draft.graph.flatMap { standings[$0] }.map {
            switch $0 {
            // Said there, this computer is that one.
            case .success(let standing) where standing.destination == .onThisMac:
                server.map(Destination.staysOn) ?? .onThisMac
            case .success(let standing): standing.destination
            case .failure(let error): .unknown(firstLine(error.message))
            }
        }
    }

    /// A graph's standing as last read; nil until it is counted.
    public func standing(of root: String) -> Result<Standing, ToolError>? {
        standings[root]
    }

    public var failedCaptures: [Capture] {
        captures.filter { $0.state == .failed }
    }

    /// What waits for the person: what there is to go over in each usable graph, and Grove's own failed captures.
    public var attention: Int {
        let counted = graphs.filter(\.usable).reduce(0) { total, graph in
            if case .success(let standing)? = standings[graph.root] { return total + standing.toGoOver }
            return total
        }
        return counted + failedCaptures.count
    }

    public func setText(_ text: String) {
        draft.text = text
        store.saveDraft(draft)
    }

    public func clear() {
        generation += 1
        pending = []
        for item in draft.items { try? FileManager.default.removeItem(at: itemFolder(item.id)) }
        draft.items = []
        draft.text = ""
        store.saveDraft(draft)
        onChange?()
    }

    /// The next usable graph, wrapping; from none, the first.
    public func nextGraph() async {
        let usable = graphs.filter(\.usable)
        guard !usable.isEmpty else { return }
        let at = usable.firstIndex { $0.root == draft.graph }
        draft.graph = usable[at.map { ($0 + 1) % usable.count } ?? 0].root
        asksForGraph = false
        store.saveDraft(draft)
        onChange?()
        await refreshDestination()
    }

    /// Reads the graphs and the draft graph's destination again. A graph that is gone or unusable is none.
    public func refresh() async {
        do {
            let listed = try await tools.graphs()
            graphs = listed
            if let root = draft.graph, !listed.contains(where: { $0.root == root && $0.usable }) {
                draft.graph = nil
                store.saveDraft(draft)
            }
            cannotWork = listed.isEmpty
            missing = await whatIsMissing(listed)
        } catch {
            // Whole, as a mistake in the configuration is said over several lines.
            cannotWork = true
            missing = [why(error).trimmingCharacters(in: .whitespacesAndNewlines)]
        }
        onChange?()
        await refreshDestination()
    }

    private func whatIsMissing(_ listed: [Graph]) async -> [String] {
        if listed.isEmpty {
            return [
                "No graph is named in ~/.config/typed-graph/config.toml: add a [[graphs]] entry with its root."
            ]
        }
        var lines = listed.filter { !$0.usable }.map { graph in
            graph.problem.map { "\(graph.name) can't be used: \($0)" } ?? "\(graph.name) can't be used"
        }
        if listed.contains(where: \.usable) {
            do {
                if try await !tools.serviceRunning() {
                    lines.append("The service isn't running, so captures wait in the inbox: run grove serve on.")
                }
            } catch {
                lines.append(
                    "grove can't say whether the service runs (\(firstLine(why(error)))): rebuild Grove.app, see "
                        + "docs/dev/building.md.")
            }
        }
        return lines
    }

    private func refreshDestination() async {
        guard let root = draft.graph else { return }
        do {
            standings[root] = .success(try await tools.standing(root: root))
        } catch {
            standings[root] = .failure(ToolError(why(error)))
        }
        onChange?()
    }

    /// Reads the standing of each usable graph, one after another; a graph that is gone is forgotten.
    public func refreshCounts() async {
        let usable = graphs.filter(\.usable).map(\.root)
        standings = standings.filter { usable.contains($0.key) }
        for root in usable {
            do {
                standings[root] = .success(try await tools.standing(root: root))
            } catch {
                standings[root] = .failure(ToolError(why(error)))
            }
        }
        onChange?()
    }

    /// Hands the text, or each item with the text as its note, to the draft's graph. False when there is nothing
    /// to send or nowhere to send it.
    public func send() -> Bool {
        guard pending.isEmpty else { return false }
        let text = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty || !draft.items.isEmpty else { return false }
        guard let root = draft.graph else {
            asksForGraph = true
            onChange?()
            return false
        }
        let sent =
            draft.items.isEmpty
            ? [Capture(text: draft.text, graphRoot: root)]
            : draft.items.map {
                Capture(text: text, item: "items/\($0.id.uuidString)/\($0.name)", graphRoot: root)
            }
        captures.append(contentsOf: sent)
        store.saveCaptures(captures)
        draft.text = ""
        draft.items = []
        store.saveDraft(draft)
        onChange?()
        for capture in sent { deliver(capture) }
        return true
    }

    /// Sends a failed capture again.
    public func retry(id: UUID) {
        guard let i = captures.firstIndex(where: { $0.id == id && $0.state == .failed }) else { return }
        captures[i].state = .sending
        captures[i].why = nil
        deliver(captures[i])
        store.saveCaptures(captures)
        onChange?()
    }

    /// Takes a failed capture back into the draft, with its item and its text after any text already there.
    public func putInBar(id: UUID) {
        guard let capture = removeFailed(id) else { return }
        if let path = capture.item {
            let parts = path.split(separator: "/", maxSplits: 2).map(String.init)
            if parts.count == 3, parts[0] == "items", let id = UUID(uuidString: parts[1]) {
                draft.items.append(Item(id: id, name: parts[2]))
            }
        }
        // Captures split from one send share the note, so it comes back once.
        if !capture.text.isEmpty, !draft.text.contains(capture.text) {
            draft.text = draft.text.isEmpty ? capture.text : draft.text + "\n\n" + capture.text
        }
        itemsChanged()
    }

    /// Drops a failed capture and its item.
    public func throwAway(id: UUID) {
        guard let capture = removeFailed(id) else { return }
        if let item = capture.item {
            try? FileManager.default.removeItem(at: folder.appendingPathComponent(item).deletingLastPathComponent())
        }
        onChange?()
    }

    private func removeFailed(_ id: UUID) -> Capture? {
        guard let i = captures.firstIndex(where: { $0.id == id && $0.state == .failed }) else { return nil }
        let capture = captures.remove(at: i)
        store.saveCaptures(captures)
        return capture
    }

    public func resumeAtLaunch() {
        for capture in captures where capture.state == .sending {
            deliver(capture)
        }
    }

    /// Waits for the captures being sent.
    public func settled() async {
        for delivery in deliveries {
            await delivery.value
        }
        deliveries = []
    }

    private func deliver(_ capture: Capture) {
        deliveries.append(
            Task {
                let failure: String?
                do {
                    if let item = capture.item {
                        let note = capture.text.isEmpty ? nil : capture.text
                        try await tools.captureFile(
                            root: capture.graphRoot, path: folder.appendingPathComponent(item).path, note: note)
                    } else {
                        try await tools.capture(root: capture.graphRoot, text: capture.text)
                    }
                    failure = nil
                } catch {
                    failure = why(error)
                }
                finish(capture.id, failure: failure)
            })
    }

    private func finish(_ id: UUID, failure: String?) {
        guard let i = captures.firstIndex(where: { $0.id == id }) else { return }
        if let failure {
            captures[i].state = .failed
            captures[i].why = failure
        } else {
            // The item is `items/<id>/<name>`; its folder goes once the capture is made.
            if let item = captures[i].item {
                try? FileManager.default.removeItem(at: folder.appendingPathComponent(item).deletingLastPathComponent())
            }
            captures.remove(at: i)
        }
        store.saveCaptures(captures)
        onChange?()
    }
}

func why(_ error: Error) -> String {
    (error as? ToolError)?.message ?? error.localizedDescription
}
