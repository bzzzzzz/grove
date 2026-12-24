import Foundation

/// What an extension has Grove show as a notification: a file that `grove notify` leaves.
public struct Notice: Sendable, Equatable {
    /// The extension's name, or `service` for the service itself.
    public var sender: String
    public var title: String
    public var body: String
    /// The path of the extension's page that a click opens.
    public var open: String?
    /// The file that a click shows in the Finder.
    public var reveal: String?
    /// One with the key of an earlier one from the same sender takes its place.
    public var key: String?

    public init(
        sender: String, title: String, body: String = "", open: String? = nil, reveal: String? = nil,
        key: String? = nil
    ) {
        self.sender = sender
        self.title = title
        self.body = body
        self.open = open
        self.reveal = reveal
        self.key = key
    }

    /// Reads the file; nil when it isn't a notice.
    public init?(file: Data) {
        struct Left: Decodable {
            var `extension`: String
            var title: String
            var body: String?
            var open: String?
            var reveal: String?
            var key: String?
        }
        guard let left = try? JSONDecoder().decode(Left.self, from: file), !left.extension.isEmpty, !left.title.isEmpty,
            left.open.map(Self.isPath) ?? true
        else { return nil }
        self.init(
            sender: left.extension, title: left.title, body: left.body ?? "", open: left.open, reveal: left.reveal,
            key: left.key)
    }

    /// Whether it is a path, and not an address of another site, as `//host` would be.
    private static func isPath(_ open: String) -> Bool {
        open.hasPrefix("/") && !open.hasPrefix("//") && !open.hasPrefix("/\\")
    }

    /// What macOS knows the notification by.
    public var identifier: String { key.map { "\(sender):\($0)" } ?? UUID().uuidString }

    /// Where a click goes.
    public enum Target: Sendable, Equatable {
        case page(name: String, path: String)
        case file(String)
        /// The graph's folder, when the file isn't there any more.
        case folder(String)
    }

    /// Nil when a click only brings Grove forward. A file is shown only when it is in one of the graphs.
    public func target(in graphs: [Graph]) -> Target? {
        if let open { return .page(name: sender, path: open) }
        guard let reveal else { return nil }
        let isThere = FileManager.default.fileExists(atPath: reveal)
        let file = Self.realPath(reveal)
        guard let graph = graphs.first(where: { $0.server == nil && file.hasPrefix(Self.realPath($0.root) + "/") }) else { return nil }
        return isThere ? .file(reveal) : .folder(graph.root)
    }

    /// Without `..`, and with the links followed as far as the path is there.
    private static func realPath(_ path: String) -> String {
        var there = URL(fileURLWithPath: path).standardizedFileURL
        var rest: [String] = []
        while !FileManager.default.fileExists(atPath: there.path), there.path != "/" {
            rest.insert(there.lastPathComponent, at: 0)
            there.deleteLastPathComponent()
        }
        return rest.reduce(there.resolvingSymlinksInPath()) { $0.appendingPathComponent($1) }.path
    }
}
