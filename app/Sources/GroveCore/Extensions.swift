import Foundation

/// An extension, as `grove extensions` tells it.
public struct Extension: Sendable, Equatable {
    public enum State: String, Sendable {
        case off
        case needsSetup = "needs_setup"
        /// On, and the service doesn't run it.
        case stopped
        case running
        case failing
        case unusable
    }

    public struct Action: Sendable, Equatable {
        public var title: String
        public var run: [String]

        public init(title: String, run: [String]) {
            self.title = title
            self.run = run
        }
    }

    /// A graph that lists it.
    public struct OnGraph: Sendable, Equatable {
        public var name: String
        public var root: String
        /// Why it isn't run there.
        public var problem: String?

        public init(name: String, root: String, problem: String? = nil) {
            self.name = name
            self.root = root
            self.problem = problem
        }
    }

    public enum Status: Sendable, Equatable {
        /// How many things wait for the person, and what it says of them.
        case attention(Int, line: String)
        case problem(String)
    }

    public var name: String
    public var title: String
    public var about: String
    public var hasPage: Bool
    /// The arguments of its setup; none when it has no setup.
    public var setup: [String]
    public var actions: [Action]
    public var isOn: Bool
    public var state: State
    public var why: String?
    public var retryAt: Date?
    /// What it needs and hasn't, in its words.
    public var missing: [String]
    /// The graphs that list it, for one that runs on a graph; nil for one that runs by itself.
    public var graphs: [OnGraph]?
    public var isMuted: Bool
    /// For one on another computer, what that is called here. It is turned on and set up there.
    public var server: String?
    /// For one that runs by itself, when it was asked.
    public var status: Status?

    public init(
        name: String, title: String, about: String = "", hasPage: Bool = false, setup: [String] = [],
        actions: [Action] = [], isOn: Bool = false, state: State, why: String? = nil, retryAt: Date? = nil,
        missing: [String] = [], graphs: [OnGraph]? = nil, isMuted: Bool = false, server: String? = nil,
        status: Status? = nil
    ) {
        self.name = name
        self.title = title
        self.about = about
        self.hasPage = hasPage
        self.setup = setup
        self.actions = actions
        self.isOn = isOn
        self.state = state
        self.why = why
        self.retryAt = retryAt
        self.missing = missing
        self.graphs = graphs
        self.isMuted = isMuted
        self.server = server
        self.status = status
    }

    /// Its state in words, as Settings shows it.
    public func stateText(time: (Date) -> String = { $0.formatted(date: .omitted, time: .shortened) }) -> String {
        switch state {
        case .off: "Off"
        case .needsSetup: "Needs setup: \(missing.joined(separator: ", "))"
        case .stopped: "On, but not running"
        case .running: "Running"
        case .failing:
            "Failing: \(why ?? "it doesn't say why"). Tried again at "
                + (retryAt.map(time) ?? "the next change")
        case .unusable: "Can't be used" + (why.map { ": \($0)" } ?? "")
        }
    }
}

/// What the app asks `grove` about its extensions.
public protocol ExtensionTools: Sendable {
    /// With `status`, each that is on is also asked for its status, which takes longer.
    func extensions(status: Bool) async throws -> [Extension]
    /// Whether the service runs in the background.
    func serviceRunning() async throws -> Bool
    /// Turns one on or off, on a graph for one that runs on a graph; a refusal throws its sentence.
    func turn(_ name: String, on: Bool, root: String?) async throws
    /// Drops its notices, or shows them again.
    func mute(_ name: String, on: Bool) async throws
    /// What its `url` prints: the address that opens its page, which may work only once.
    func pageAddress(_ name: String, path: String?) async throws -> String
}

/// A line of an extension in the menu.
public enum ExtensionLine: Equatable, Sendable {
    /// Opens its page.
    case page(name: String, title: String)
    /// Runs `grove` with these arguments in a terminal. `isUnder` when it comes below its page's line.
    case action(title: String, arguments: [String], isUnder: Bool)
}

/// The extensions, as last read, and what the person changes about them.
@MainActor
public final class Extensions {
    public private(set) var list: [Extension] = []
    /// Why `grove` can't list them.
    public private(set) var problem: String?
    /// Nil until it is asked, and when `grove` can't say.
    public private(set) var isServiceRunning: Bool?
    /// Something is being changed, which one at a time is.
    public private(set) var isChanging = false
    /// Why the last change of an extension was refused, by its name.
    public private(set) var refusals: [String: String] = [:]
    public var onChange: (() -> Void)?

    private let tools: ExtensionTools
    /// Counts the changes, so what was read before one isn't shown after it.
    private var changes = 0

    public init(tools: ExtensionTools) {
        self.tools = tools
    }

    public subscript(name: String) -> Extension? { list.first { $0.name == name } }

    /// Reads the list again. Without `status`, what each said before stays.
    public func refresh(status: Bool = false) async {
        let started = changes
        let read: Result<[Extension], Error>
        do { read = .success(try await tools.extensions(status: status)) } catch { read = .failure(error) }
        let service = try? await tools.serviceRunning()
        guard started == changes else { return }
        switch read {
        case .success(var new):
            if !status {
                for index in new.indices where new[index].isOn { new[index].status = self[new[index].name]?.status }
            }
            list = new
            problem = nil
        case .failure(let error): problem = why(error)
        }
        isServiceRunning = service
        onChange?()
    }

    public func turn(_ name: String, on: Bool, root: String? = nil) async {
        await change(name) { try await self.tools.turn(name, on: on, root: root) }
    }

    public func mute(_ name: String, on: Bool) async {
        await change(name) { try await self.tools.mute(name, on: on) }
    }

    private func change(_ name: String, _ step: () async throws -> Void) async {
        guard !isChanging else { return }
        isChanging = true
        refusals = [:]
        onChange?()
        do { try await step() } catch { refusals[name] = why(error) }
        changes += 1
        isChanging = false
        await refresh()
    }

    /// What waits for the person in those that run by themselves. Those on a graph are counted with the graph.
    public var attention: Int {
        list.reduce(0) { total, one in
            guard one.isOn, one.graphs == nil, case .attention(let count, _)? = one.status else { return total }
            return total + count
        }
    }

    /// What the menu offers: the pages and the actions of those that are on.
    public var lines: [ExtensionLine] {
        list.filter(\.isOn).flatMap { one in
            var lines: [ExtensionLine] = one.hasPage ? [.page(name: one.name, title: Self.pageTitle(one))] : []
            guard one.state != .needsSetup, one.state != .unusable else { return lines }
            for action in one.actions {
                let title = one.hasPage ? action.title : "\(one.title): \(action.title)"
                if let graphs = one.graphs {
                    for graph in graphs where graph.problem == nil {
                        lines.append(
                            .action(
                                title: "\(title) in \(graph.name)",
                                arguments: ["--graph", graph.root, one.name] + action.run, isUnder: one.hasPage))
                    }
                } else {
                    lines.append(.action(title: title, arguments: [one.name] + action.run, isUnder: one.hasPage))
                }
            }
            return lines
        }
    }

    /// Its title, and beside it what is wrong or what waits.
    private static func pageTitle(_ one: Extension) -> String {
        switch (one.state, one.status) {
        case (.needsSetup, _): "\(one.title): needs setup"
        case (.unusable, _): "\(one.title): can't be used"
        case (.failing, _): "\(one.title): failing" + (one.why.map { ": \(cut($0))" } ?? "")
        case (.stopped, _): "\(one.title): not running"
        case (_, .attention(let count, let line)?) where count > 0 && !line.isEmpty: "\(one.title): \(cut(line))"
        case (_, .problem(let why)?): "\(one.title): can't tell: \(cut(why))"
        default: one.title
        }
    }

    /// The arguments that run its setup, on a graph for one that runs on a graph; nil when it has none.
    public func setupArguments(_ name: String, graphs: [Graph]) -> [String]? {
        guard let one = self[name], !one.setup.isEmpty else { return nil }
        guard let own = one.graphs else { return [name] + one.setup }
        guard let root = own.first?.root ?? graphs.first(where: \.usable)?.root else { return nil }
        return ["--graph", root, name] + one.setup
    }
}

/// The first line, cut to 60 characters, for the menu.
public func cut(_ text: String) -> String {
    let line = firstLine(text)
    return line.count > 60 ? "\(line.prefix(60))…" : line
}
