import Foundation
import GroveCore

/// Runs the `grove` program.
public struct GroveCommand: Tools {
    private let path: URL?

    /// With a path, runs that program; without one, looks for `grove` each time.
    public init(path: URL? = nil) {
        self.path = path
    }

    /// The `grove` inside Grove.app, which has none under `swift run`.
    public static var bundled: URL? {
        let grove = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/grove")
        return FileManager.default.isExecutableFile(atPath: grove.path) ? grove : nil
    }

    /// The app's own `grove`, else, as an app opened from the Finder has no shell PATH, where `grove` gets installed.
    public static func locate() -> URL? {
        if let bundled { return bundled }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return ["\(home)/.cargo/bin", "/opt/homebrew/bin", "/usr/local/bin"]
            .map { URL(fileURLWithPath: $0).appendingPathComponent("grove") }
            .first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }

    public func graphs() async throws -> [Graph] {
        let out = try await succeed(["graphs"])
        return try JSONDecoder().decode([Graph].self, from: out)
    }

    public func serviceRunning() async throws -> Bool {
        struct Status: Decodable { var running: Bool }
        let out = try await succeed(["serve", "status"])
        return try JSONDecoder().decode(Status.self, from: out).running
    }

    public func standing(root: String) async throws -> Standing {
        try Self.parse(status: try await succeed(["--graph", root, Standing.classifier, "status"]))
    }

    /// Reads what `grove classify status` prints; keys other than these are ignored.
    private static func parse(status: Data) throws -> Standing {
        struct Status: Decodable {
            struct Agent: Decodable {
                var ollama: String?
                var command: String?
            }
            /// Where the files go, as `grove` works it out. Not there from a classifier of before it said so.
            struct Destination: Decodable {
                var kind: String
                var to: String?
            }
            var on: Bool
            var agent: Agent?
            var destination: Destination?
            var waiting: Int
            var unsure: Int
            var failed: Int
            /// Not there from a classifier of before there were suggestions, as on another machine, which says `filed`.
            var suggested: Int?
            var asked: Int?
            var filed: Int?
            var last_run: String?
        }
        let status = try JSONDecoder().decode(Status.self, from: status)
        let said: Destination? =
            switch status.destination?.kind {
            // Said there, "this Mac" is the computer that has the graph, which the bar names.
            case "stays": .onThisMac
            case "goes": .goesTo(status.destination?.to ?? "")
            case "nothing": .nothingSent
            default: nil
            }
        let destination: Destination =
            if let said {
                said
            } else if status.on, let agent = status.agent {
                if agent.ollama != nil {
                    .onThisMac
                } else if let command = agent.command {
                    .goesTo(command)
                } else {
                    .nothingSent
                }
            } else {
                .nothingSent
            }
        return Standing(
            destination: destination, waiting: status.waiting + (status.asked ?? 0), unsure: status.unsure, failed: status.failed,
            suggested: status.suggested ?? status.filed ?? 0, lastRun: status.last_run)
    }

    /// The commands the app installs in `/usr/local/bin`: `grove`, and `upheap`, Upheap's command line, beside it.
    public static let installed = ["grove", "upheap"]

    /// The AppleScript that links each of [`installed`] in `/usr/local/bin` to the one beside `grove`, asking macOS for
    /// the administrator password.
    public static func linkScript(grove: URL) -> String {
        let folder = grove.deletingLastPathComponent()
        let links = installed.map { name in
            "ln -sfn \(shellQuoted(folder.appendingPathComponent(name).path)) /usr/local/bin/\(name)"
        }
        let shell = (["mkdir -p /usr/local/bin"] + links).joined(separator: " && ")
        let escaped = shell.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"")
        return "do shell script \"\(escaped)\" with administrator privileges"
    }

    public func capture(root: String, text: String) async throws {
        _ = try await succeed(["--graph", root, "capture", "--tell", "--text", text])
    }

    public func captureFile(root: String, path: String, note: String?) async throws {
        _ = try await succeed(["--graph", root, "capture", "--tell", path] + (note.map { ["--note", $0] } ?? []))
    }

    func succeed(_ arguments: [String]) async throws -> Data {
        let result = try await finish(arguments)
        guard result.code == 0 else { throw ToolError(Self.reason(result)) }
        return result.out
    }

    /// The message of a refusal, which `grove` prints as JSON; anything else as it is.
    private static func reason(_ result: Result) -> String {
        struct Refusal: Decodable { var message: String }
        if let refusal = try? JSONDecoder().decode(Refusal.self, from: result.err) { return refusal.message }
        let why = String(decoding: result.err, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        return why.isEmpty ? "grove ended with code \(result.code)" : why
    }

    private func finish(_ arguments: [String]) async throws -> Result {
        try await run(try program(), arguments)
    }

    func program() throws -> URL {
        guard let program = path ?? Self.locate() else {
            throw ToolError("grove isn't in Grove.app or ~/.cargo/bin: build Grove.app as docs/dev/building.md says")
        }
        return program
    }

    private struct Result: Sendable {
        var code: Int32
        var out: Data
        var err: Data
    }

    /// How many calls run at once; the others wait without holding a thread. Each call blocks two threads of
    /// the shared pool, and with all of them blocked none would ever end.
    private static let calls = {
        let queue = OperationQueue()
        queue.maxConcurrentOperationCount = 8
        return queue
    }()

    /// Runs off the main thread, reading both pipes at once so a full one can't stall the program.
    private func run(_ program: URL, _ arguments: [String]) async throws -> Result {
        try await withCheckedThrowingContinuation { continuation in
            Self.calls.addOperation {
                let process = Process()
                process.executableURL = program
                process.arguments = arguments
                let folder = program.deletingLastPathComponent().path
                process.environment = [
                    "PATH": "\(folder):/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
                    "HOME": NSHomeDirectory(),
                ]
                let out = Pipe()
                let err = Pipe()
                process.standardOutput = out
                process.standardError = err
                do {
                    try process.run()
                } catch {
                    continuation.resume(throwing: error)
                    return
                }
                let errData = Collected()
                let reading = DispatchGroup()
                reading.enter()
                DispatchQueue.global().async {
                    errData.data = err.fileHandleForReading.readDataToEndOfFile()
                    reading.leave()
                }
                let outData = out.fileHandleForReading.readDataToEndOfFile()
                reading.wait()
                process.waitUntilExit()
                continuation.resume(
                    returning: Result(code: process.terminationStatus, out: outData, err: errData.data))
            }
        }
    }
}

/// Holds what the second reader got; read only after its group has left.
private final class Collected: @unchecked Sendable {
    var data = Data()
}
