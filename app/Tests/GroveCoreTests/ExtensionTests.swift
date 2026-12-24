import Foundation
import Testing
import GroveCore

@testable import GroveTools

/// A `grove` with the extensions it is given; what is done is recorded, and what it is told to refuse is refused.
@MainActor
final class FakeExtensions: ExtensionTools {
    var list: [Extension] = []
    var service = true
    var refusal: String?
    var done: [String] = []
    /// What each asking for an address gives, the last again and again.
    var addresses: [Result<String, ToolError>] = [.success("http://127.0.0.1:4871/")]
    var paths: [String?] = []
    /// Runs while the list is read.
    var whileListing: (() async -> Void)?

    func extensions(status: Bool) async throws -> [Extension] {
        let read = list
        let meanwhile = whileListing
        whileListing = nil
        await meanwhile?()
        return read.map { one in
            var one = one
            if !status { one.status = nil }
            return one
        }
    }

    func serviceRunning() async throws -> Bool { service }

    func turn(_ name: String, on: Bool, root: String?) async throws {
        if let refusal { throw ToolError(refusal) }
        done.append("\(on ? "enable" : "disable") \(name)" + (root.map { " on \($0)" } ?? ""))
        for index in list.indices where list[index].name == name {
            list[index].isOn = on
            list[index].state = on ? .running : .off
        }
    }

    func mute(_ name: String, on: Bool) async throws { done.append("\(on ? "mute" : "unmute") \(name)") }

    func pageAddress(_ name: String, path: String?) async throws -> String {
        paths.append(path)
        return try (addresses.count > 1 ? addresses.removeFirst() : addresses[0]).get()
    }
}

@MainActor
@Suite struct ExtensionTests {
    let tools = FakeExtensions()

    func read(_ list: [Extension]) async -> Extensions {
        tools.list = list
        let extensions = Extensions(tools: tools)
        await extensions.refresh(status: true)
        return extensions
    }

    @Test func statesInWords() {
        let at = Date(timeIntervalSince1970: 0)
        let time: (Date) -> String = { _ in "10:15" }
        let told: [(Extension, String)] = [
            (Extension(name: "a", title: "A", state: .off), "Off"),
            (Extension(name: "a", title: "A", state: .running), "Running"),
            (Extension(name: "a", title: "A", state: .stopped), "On, but not running"),
            (Extension(name: "a", title: "A", state: .needsSetup, missing: ["a token", "a graph"]), "Needs setup: a token, a graph"),
            (Extension(name: "a", title: "A", state: .failing, why: "it broke", retryAt: at), "Failing: it broke. Tried again at 10:15"),
            (Extension(name: "a", title: "A", state: .failing, why: "it broke"), "Failing: it broke. Tried again at the next change"),
            (Extension(name: "a", title: "A", state: .unusable, why: "too new"), "Can't be used: too new"),
        ]
        for (one, text) in told { #expect(one.stateText(time: time) == text) }
    }

    @Test func theMenuHasThePagesAndActionsOfThoseThatAreOn() async {
        let act = Extension.Action(title: "Look", run: ["look", "-a"])
        let extensions = await read([
            Extension(name: "off", title: "Off", hasPage: true, actions: [act], state: .off),
            Extension(name: "read", title: "Reader", hasPage: true, actions: [act], isOn: true, state: .running),
            Extension(
                name: "todo", title: "Todo", hasPage: true, isOn: true, state: .running,
                status: .attention(3, line: "3 to decide\nand more")),
            Extension(
                name: "calm", title: "Calm", hasPage: true, isOn: true, state: .running,
                status: .attention(0, line: "Nothing")),
            Extension(name: "bad", title: "Bad", hasPage: true, isOn: true, state: .failing, why: "it ended"),
            Extension(name: "new", title: "New", hasPage: true, actions: [act], isOn: true, state: .needsSetup),
            Extension(name: "plain", title: "Plain", actions: [act], isOn: true, state: .running),
            Extension(
                name: "each", title: "Each", actions: [act], isOn: true, state: .running,
                graphs: [.init(name: "Life", root: "/g/Life"), .init(name: "B", root: "/g/B", problem: "gone")]),
        ])
        #expect(
            extensions.lines == [
                .page(name: "read", title: "Reader"),
                .action(title: "Look", arguments: ["read", "look", "-a"], isUnder: true),
                .page(name: "todo", title: "Todo: 3 to decide"),
                .page(name: "calm", title: "Calm"),
                .page(name: "bad", title: "Bad: failing: it ended"),
                .page(name: "new", title: "New: needs setup"),
                .action(title: "Plain: Look", arguments: ["plain", "look", "-a"], isUnder: false),
                .action(
                    title: "Each: Look in Life", arguments: ["--graph", "/g/Life", "each", "look", "-a"], isUnder: false),
            ])
    }

    @Test func attentionLeavesOutThoseOnAGraph() async {
        let extensions = await read([
            Extension(name: "a", title: "A", isOn: true, state: .running, status: .attention(3, line: "3")),
            Extension(name: "b", title: "B", isOn: true, state: .running, status: .problem("no")),
            Extension(name: "c", title: "C", isOn: true, state: .running, graphs: [], status: .attention(5, line: "5")),
        ])
        #expect(extensions.attention == 3)
        // Read without asking them, what they said stays, until one is off.
        await extensions.refresh()
        #expect(extensions.attention == 3)
        await extensions.turn("a", on: false)
        #expect(extensions.attention == 0)
    }

    @Test func aRefusalIsKeptUntilTheNextChange() async {
        let extensions = await read([Extension(name: "a", title: "A", state: .off)])
        tools.refusal = "A can't be turned on"
        await extensions.turn("a", on: true)
        #expect(extensions.refusals == ["a": "A can't be turned on"])
        #expect(extensions["a"]?.isOn == false)
        await extensions.refresh()
        #expect(extensions.refusals.count == 1)
        tools.refusal = nil
        await extensions.turn("a", on: true, root: "/g/Life")
        #expect(extensions.refusals == [:])
        #expect(tools.done == ["enable a on /g/Life"])
    }

    @Test func whatWasReadBeforeAChangeIsntShownAfterIt() async {
        let extensions = await read([Extension(name: "a", title: "A", state: .off)])
        tools.whileListing = { await extensions.turn("a", on: true) }
        await extensions.refresh()
        #expect(extensions["a"]?.isOn == true)
    }

    @Test func setupRunsOnAGraphOnlyForOneThatDoes() async {
        let graphs = [Graph(name: "B", root: "/g/B", usable: false), Graph(name: "Life", root: "/g/Life", usable: true)]
        let extensions = await read([
            Extension(name: "a", title: "A", setup: ["setup"], state: .needsSetup),
            Extension(name: "b", title: "B", setup: ["setup"], state: .needsSetup, graphs: []),
            Extension(name: "c", title: "C", state: .needsSetup),
        ])
        #expect(extensions.setupArguments("a", graphs: graphs) == ["a", "setup"])
        #expect(extensions.setupArguments("b", graphs: graphs) == ["--graph", "/g/Life", "b", "setup"])
        #expect(extensions.setupArguments("c", graphs: graphs) == nil)
    }
}

@Suite struct GroveExtensionsTests {
    @Test func readsTheList() async throws {
        let json = """
            [{"name":"upheap","description":{"api":1,"title":"Upheap","about":"Tasks","scope":"person","page":true,
              "setup":["setup"],"actions":[{"title":"Open","run":["open"]}],"new":1},"on":true,"state":"failing",
              "why":"it ended","retry_at":"2026-12-23T10:15:00+01:00","muted":true,
              "status":{"attention":2,"line":"2 to decide"}},
             {"name":"classify","description":{"api":1,"title":"Classifier","about":"Files","scope":"graph"},"on":true,
              "state":"running","graphs":[{"name":"Life","root":"/g/Life","problem":"gone","status":{"problem":"x"}}],
              "muted":false},
             {"name":"bot","description":{"api":1,"title":"Bot","about":"","scope":"person"},"on":false,
              "state":"needs_setup","missing":[{"config":"owner","title":"the owner"},{"secret":"token","title":"the token"}],
              "muted":false,"status":{"problem":"no answer"}},
             {"name":"odd","on":false,"state":"unusable","why":"too new","muted":false},
             {"name":"later","on":false,"state":"asleep","muted":false}]
            """
        let (grove, args) = try fakeGrove(stdout: json)
        let list = try await GroveCommand(path: grove).extensions(status: true)
        #expect(try String(contentsOf: args, encoding: .utf8) == "extensions\n--status\n")
        #expect(
            list == [
                Extension(
                    name: "upheap", title: "Upheap", about: "Tasks", hasPage: true, setup: ["setup"],
                    actions: [.init(title: "Open", run: ["open"])], isOn: true, state: .failing, why: "it ended",
                    retryAt: Date(timeIntervalSince1970: 1_798_017_300), isMuted: true,
                    status: .attention(2, line: "2 to decide")),
                Extension(
                    name: "classify", title: "Classifier", about: "Files", isOn: true, state: .running,
                    graphs: [.init(name: "Life", root: "/g/Life", problem: "gone")]),
                Extension(
                    name: "bot", title: "Bot", state: .needsSetup, missing: ["the owner", "the token"],
                    status: .problem("no answer")),
                Extension(name: "odd", title: "odd", state: .unusable, why: "too new"),
                Extension(name: "later", title: "later", state: .unusable, why: "Grove doesn't know the state asleep"),
            ])
    }

    @Test func eachChangePassesItsArguments() async throws {
        let (grove, args) = try fakeGrove(stdout: "http://127.0.0.1:4871/g")
        let command = GroveCommand(path: grove)
        try await command.turn("browse", on: true, root: nil)
        try await command.turn("classify", on: false, root: "/g/My Life")
        try await command.mute("browse", on: true)
        try await command.mute("browse", on: false)
        #expect(try await command.pageAddress("browse", path: "/a b") == "http://127.0.0.1:4871/g\n")
        _ = try await command.pageAddress("browse", path: nil)
        #expect(
            try String(contentsOf: args, encoding: .utf8).split(separator: "\n").joined(separator: " ")
                == "extensions enable browse --graph /g/My Life extensions disable classify extensions mute browse "
                + "extensions unmute browse browse url --path /a b browse url")
    }

    @Test func aRefusalInJSONIsItsSentence() async throws {
        let (grove, _) = try fakeGrove(exit: 3, stderr: #"{"code":"not_allowed","message":"Papers doesnt allow it"}"#)
        await #expect(throws: ToolError("Papers doesnt allow it")) {
            try await GroveCommand(path: grove).turn("a", on: true, root: "/g/Papers")
        }
    }

    @Test func theTerminalFileRunsGroveWithItsArgumentsAsTheyAre() async throws {
        let (grove, args) = try fakeGrove()
        // Beside a folder whose name a shell would read otherwise.
        let odd = grove.deletingLastPathComponent().appendingPathComponent("it's $(odd) \"folder\"")
        try FileManager.default.createDirectory(at: odd, withIntermediateDirectories: true)
        let moved = odd.appendingPathComponent("grove")
        try FileManager.default.moveItem(at: grove, to: moved)
        let words = ["it's", "$(touch x)", "a; b", "`c`", "\\", "\"", "*", ""]
        let file = try GroveCommand(path: moved).terminalFile(words)
        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        #expect(mode == 0o700)
        let process = Process()
        process.executableURL = file
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        process.waitUntilExit()
        #expect(try String(contentsOf: args, encoding: .utf8) == words.map { $0 + "\n" }.joined())
        #expect(!FileManager.default.fileExists(atPath: file.deletingLastPathComponent().path))
    }
}
