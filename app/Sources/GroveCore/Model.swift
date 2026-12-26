import Foundation

/// A graph of the person's configuration, as `grove graphs` lists it.
public struct Graph: Codable, Sendable, Equatable {
    public var name: String
    public var root: String
    public var usable: Bool
    /// Why it can't be used, as `grove graphs` says.
    public var problem: String?
    /// For one on another computer, what that is called here, and the graph's name there.
    public var server: String?
    public var remoteName: String?

    enum CodingKeys: String, CodingKey {
        case name, root, usable, problem, server
        case remoteName = "remote_name"
    }

    public init(
        name: String, root: String, usable: Bool, problem: String? = nil, server: String? = nil,
        remoteName: String? = nil
    ) {
        self.name = name
        self.root = root
        self.usable = usable
        self.problem = problem
        self.server = server
        self.remoteName = remoteName
    }

    /// The extension whose page goes over it: the classifier, where the graph is.
    public var reviewer: String { Standing.classifier + (server.map { "@\($0)" } ?? "") }

    /// Where that page goes over it, by the name it has there.
    public var reviewPath: String {
        let plain = CharacterSet(charactersIn: "a"..."z").union(CharacterSet(charactersIn: "A"..."Z"))
            .union(CharacterSet(charactersIn: "0123456789-._~"))
        let name = remoteName ?? name
        return "/g/" + (name.addingPercentEncoding(withAllowedCharacters: plain) ?? name)
    }
}

/// Where a graph's files go when they are classified.
public enum Destination: Sendable, Equatable {
    case onThisMac
    /// On the other computer that has the graph.
    case staysOn(String)
    case goesTo(String)
    case nothingSent
    case unknown(String)

    public var text: String {
        switch self {
        case .onThisMac: "stays on this Mac"
        case .staysOn(let server): "stays on \(server)"
        case .goesTo(let program): "goes to \(program)"
        case .nothingSent: "nothing is sent"
        case .unknown(let why): "can't tell: \(why)"
        }
    }
}

/// Where a graph's classifier stands: where its files go, and what waits for the person or the classifier.
public struct Standing: Sendable, Equatable {
    /// The extension it is asked of, whose page goes over what there is.
    public static let classifier = "classify"

    public var destination: Destination
    public var waiting: Int
    public var unsure: Int
    public var failed: Int
    public var suggested: Int
    public var lastRun: String?
    /// What its page has to go over.
    public var toGoOver: Int { suggested + unsure + failed }

    public init(
        destination: Destination, waiting: Int = 0, unsure: Int = 0, failed: Int = 0, suggested: Int = 0,
        lastRun: String? = nil
    ) {
        self.destination = destination
        self.waiting = waiting
        self.unsure = unsure
        self.failed = failed
        self.suggested = suggested
        self.lastRun = lastRun
    }
}

/// A file, folder or picture in the draft; its bytes are at `items/<id>/<name>` in Grove's folder.
public struct Item: Codable, Sendable, Equatable, Identifiable {
    public var id: UUID
    public var name: String

    public init(id: UUID = UUID(), name: String) {
        self.id = id
        self.name = name
    }
}

/// What is typed or dropped in the bar and not sent, and the graph it will go to.
public struct Draft: Codable, Sendable, Equatable {
    public var text = ""
    public var graph: String?
    public var items: [Item] = []

    public init(text: String = "", graph: String? = nil, items: [Item] = []) {
        self.text = text
        self.graph = graph
        self.items = items
    }

    public init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        text = try values.decodeIfPresent(String.self, forKey: .text) ?? ""
        graph = try values.decodeIfPresent(String.self, forKey: .graph)
        items = try values.decodeIfPresent([Item].self, forKey: .items) ?? []
    }
}

/// One thought handed over and not yet known to be in an inbox.
public struct Capture: Codable, Sendable, Equatable {
    public enum State: String, Codable, Sendable {
        case sending
        case failed
    }

    public var id: UUID
    /// The thought, or the note of an item (empty for none).
    public var text: String
    /// For an item, its path relative to Grove's folder: `items/<id>/<name>`.
    public var item: String?
    public var graphRoot: String
    public var state: State
    public var why: String?

    public init(
        id: UUID = UUID(), text: String, item: String? = nil, graphRoot: String, state: State = .sending,
        why: String? = nil
    ) {
        self.id = id
        self.text = text
        self.item = item
        self.graphRoot = graphRoot
        self.state = state
        self.why = why
    }

    /// What the menu calls it: the item's file name, else the thought's first line cut to 40 characters.
    public var title: String {
        if let item { return URL(fileURLWithPath: item).lastPathComponent }
        let line = firstLine(text.trimmingCharacters(in: .whitespacesAndNewlines))
        if line.isEmpty { return "a thought" }
        return line.count > 40 ? "\(line.prefix(40))…" : line
    }
}

public struct ToolError: Error, Sendable, Equatable {
    public var message: String

    public init(_ message: String) {
        self.message = message
    }
}

/// What the core asks `grove`.
public protocol Tools: Sendable {
    func graphs() async throws -> [Graph]
    /// Whether the service runs in the background.
    func serviceRunning() async throws -> Bool
    func standing(root: String) async throws -> Standing
    /// Puts a text in the graph's inbox. A notice says what becomes of it.
    func capture(root: String, text: String) async throws
    /// The same for a file or folder at an absolute path, with a note.
    func captureFile(root: String, path: String, note: String?) async throws
}

func firstLine(_ text: String) -> String {
    text.split(whereSeparator: \.isNewline).first.map(String.init) ?? text
}
