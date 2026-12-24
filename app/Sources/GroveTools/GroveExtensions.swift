import Foundation
import GroveCore

extension GroveCommand: ExtensionTools {
    public func extensions(status: Bool) async throws -> [Extension] {
        try Self.parse(extensions: try await succeed(["extensions"] + (status ? ["--status"] : [])))
    }

    public func turn(_ name: String, on: Bool, root: String?) async throws {
        _ = try await succeed((root.map { ["--graph", $0] } ?? []) + ["extensions", on ? "enable" : "disable", name])
    }

    public func mute(_ name: String, on: Bool) async throws {
        _ = try await succeed(["extensions", on ? "mute" : "unmute", name])
    }

    public func pageAddress(_ name: String, path: String?) async throws -> String {
        String(decoding: try await succeed([name, "url"] + (path.map { ["--path", $0] } ?? [])), as: UTF8.self)
    }

    /// Reads what `grove extensions` prints; keys other than these are ignored.
    private static func parse(extensions: Data) throws -> [Extension] {
        struct Row: Decodable {
            struct Description: Decodable {
                struct Action: Decodable {
                    var title: String
                    var run: [String]
                }
                var title: String
                var about: String
                var page: Bool?
                var setup: [String]?
                var actions: [Action]?
            }
            struct Need: Decodable { var title: String }
            struct OnGraph: Decodable {
                var name: String
                var root: String
                var problem: String?
            }
            struct Status: Decodable {
                var attention: Int?
                var line: String?
                var problem: String?
            }
            var name: String
            var description: Description?
            var on: Bool
            var state: String
            var why: String?
            var retry_at: String?
            var missing: [Need]?
            var graphs: [OnGraph]?
            var muted: Bool?
            var server: String?
            var status: Status?
        }
        return try JSONDecoder().decode([Row].self, from: extensions).map { row in
            let state = Extension.State(rawValue: row.state)
            return Extension(
                name: row.name, title: row.description?.title ?? row.name, about: row.description?.about ?? "",
                hasPage: row.description?.page ?? false, setup: row.description?.setup ?? [],
                actions: (row.description?.actions ?? []).map { .init(title: $0.title, run: $0.run) }, isOn: row.on,
                state: state ?? .unusable,
                why: state == nil ? "Grove doesn't know the state \(row.state)" : row.why,
                retryAt: row.retry_at.flatMap { ISO8601DateFormatter().date(from: $0) },
                missing: (row.missing ?? []).map(\.title),
                graphs: row.graphs?.map { .init(name: $0.name, root: $0.root, problem: $0.problem) },
                isMuted: row.muted ?? false, server: row.server,
                status: row.status.map { status in
                    if let problem = status.problem { return .problem(problem) }
                    return .attention(status.attention ?? 0, line: status.line ?? "")
                })
        }
    }

    /// A file that Terminal, or the app the person opens `.command` files with, runs: `grove` with these arguments. It
    /// deletes itself when it runs.
    public func terminalFile(_ arguments: [String]) throws -> URL {
        let program = try program()
        let files = FileManager.default
        let folder = files.temporaryDirectory.appendingPathComponent("grove-\(UUID().uuidString)")
        try files.createDirectory(
            at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        // The Terminal window has the file's name as its title.
        let file = folder.appendingPathComponent("Grove.command")
        let script = """
            #!/bin/sh
            /bin/rm -f \(shellQuoted(file.path))
            /bin/rmdir \(shellQuoted(folder.path))
            clear
            exec \(([program.path] + arguments).map(shellQuoted).joined(separator: " "))

            """
        try Data(script.utf8).write(to: file)
        try files.setAttributes([.posixPermissions: 0o700], ofItemAtPath: file.path)
        return file
    }
}

/// A word that a shell takes as it is, whatever is in it.
func shellQuoted(_ word: String) -> String {
    "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
}
