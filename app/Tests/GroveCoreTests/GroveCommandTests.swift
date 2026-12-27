import Carbon
import Foundation
import Testing
import GroveCore

@testable import GroveTools

/// A `grove` that is a shell script: it records its arguments, prints and exits as told.
func fakeGrove(exit code: Int = 0, stdout: String = "", stderr: String = "") throws -> (grove: URL, args: URL) {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("fake-grove-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let grove = dir.appendingPathComponent("grove")
    let args = dir.appendingPathComponent("args")
    let script = """
        #!/bin/sh
        for a in "$@"; do printf '%s\\n' "$a" >> '\(args.path)'; done
        cat <<'OUT'
        \(stdout)
        OUT
        echo '\(stderr)' >&2
        exit \(code)
        """
    try script.write(to: grove, atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: grove.path)
    return (grove, args)
}

@Suite struct GroveCommandTests {
    @Test(.timeLimit(.minutes(1))) func manyCallsAtOnceAllEnd() async throws {
        let (grove, _) = try fakeGrove(stdout: "x")
        let script = try String(contentsOf: grove, encoding: .utf8)
        try (script.replacingOccurrences(of: "#!/bin/sh", with: "#!/bin/sh\nsleep 0.1"))
            .write(to: grove, atomically: false, encoding: .utf8)
        let command = GroveCommand(path: grove)
        try await withThrowingTaskGroup(of: String.self) { group in
            for _ in 0..<120 {
                group.addTask { try await command.pageAddress("browse", path: nil) }
            }
            var ended = 0
            for try await _ in group { ended += 1 }
            #expect(ended == 120)
        }
    }

    @Test func aRefusalIsTheMessage() async throws {
        let (grove, _) = try fakeGrove(exit: 4, stderr: "the inbox cannot be written")
        await #expect(throws: ToolError("the inbox cannot be written")) {
            try await GroveCommand(path: grove).capture(root: "/g/Life", text: "a")
        }
    }

    @Test func graphsIgnoreUnknownKeys() async throws {
        let json = #"[{"name":"Life","root":"/g/Life","usable":true,"extra":1},{"name":"B","root":"/g/B","usable":false}]"#
        let (grove, args) = try fakeGrove(stdout: json)
        let graphs = try await GroveCommand(path: grove).graphs()
        #expect(graphs == [Graph(name: "Life", root: "/g/Life", usable: true), Graph(name: "B", root: "/g/B", usable: false)])
        #expect(try String(contentsOf: args, encoding: .utf8) == "graphs\n")
    }

    @Test func aGraphElsewhereIsReviewedThere() async throws {
        let json = #"[{"name":"Life (home)","root":"home:Life","usable":true,"server":"home","remote_name":"Life"}]"#
        let (grove, _) = try fakeGrove(stdout: json)
        let graph = try #require(try await GroveCommand(path: grove).graphs().first)
        #expect(graph.reviewer == "classify@home")
        #expect(graph.reviewPath == "/g/Life")
        #expect(Graph(name: "Life", root: "/g/Life", usable: true).reviewer == "classify")
    }

    @Test func graphsReadTheProblem() async throws {
        let json = #"[{"name":"B","root":"/g/B","usable":false,"problem":"no graph.toml"}]"#
        let (grove, _) = try fakeGrove(stdout: json)
        let graphs = try await GroveCommand(path: grove).graphs()
        #expect(graphs == [Graph(name: "B", root: "/g/B", usable: false, problem: "no graph.toml")])
    }

    @Test func serviceRunningReadsTheStatus() async throws {
        let (grove, args) = try fakeGrove(stdout: #"{"running":true}"#)
        #expect(try await GroveCommand(path: grove).serviceRunning())
        #expect(try String(contentsOf: args, encoding: .utf8) == "serve\nstatus\n")
        let (off, _) = try fakeGrove(stdout: #"{"running":false}"#)
        #expect(try await GroveCommand(path: off).serviceRunning() == false)
    }

    @Test func destinationShapes() async throws {
        let counts = #""waiting":0,"unsure":0,"failed":0,"suggested":0,"last_run":null"#
        let shapes: [(String, Destination)] = [
            (#"{"on":true,"agent":{"ollama":"m"},\#(counts)}"#, .onThisMac),
            (#"{"on":true,"agent":{"command":"claude"},\#(counts)}"#, .goesTo("claude")),
            (#"{"on":true,"agent":null,\#(counts)}"#, .nothingSent),
            (#"{"on":false,"agent":{"command":"claude"},\#(counts)}"#, .nothingSent),
            // What `grove` says comes before what the agent is.
            (#"{"on":true,"agent":{"ollama":"m"},"destination":{"kind":"stays","on":"this computer"},\#(counts)}"#, .onThisMac),
            (#"{"on":true,"agent":{"command":"x"},"destination":{"kind":"goes","to":"claude"},\#(counts)}"#, .goesTo("claude")),
            (#"{"on":true,"agent":{"command":"claude"},"destination":{"kind":"nothing"},\#(counts)}"#, .nothingSent),
            (#"{"on":true,"agent":{"command":"claude"},"destination":{"kind":"new"},\#(counts)}"#, .goesTo("claude")),
        ]
        for (json, expected) in shapes {
            let (grove, args) = try fakeGrove(stdout: json)
            #expect(try await GroveCommand(path: grove).standing(root: "/g/Life").destination == expected)
            #expect(try String(contentsOf: args, encoding: .utf8) == "--graph\n/g/Life\nclassify\nstatus\n")
        }
    }

    @Test func standingReadsTheCounts() async throws {
        let run =
            #"{"on":true,"agent":{"ollama":"m"},"waiting":2,"asked":5,"unsure":1,"failed":3,"suggested":4,"last_run":"ended well\nat noon","extra":1}"#
        let (grove, _) = try fakeGrove(stdout: run)
        #expect(
            try await GroveCommand(path: grove).standing(root: "/g/Life")
                == Standing(
                    destination: .onThisMac, waiting: 7, unsure: 1, failed: 3, suggested: 4, lastRun: "ended well\nat noon"))
        let older = #"{"on":true,"agent":null,"waiting":2,"unsure":0,"failed":0,"filed":4,"last_run":null}"#
        let (remote, _) = try fakeGrove(stdout: older)
        #expect(try await GroveCommand(path: remote).standing(root: "/g/Life").toGoOver == 4)
        let never = #"{"on":true,"agent":null,"waiting":0,"unsure":0,"failed":0,"suggested":0,"last_run":null}"#
        let (quiet, _) = try fakeGrove(stdout: never)
        #expect(try await GroveCommand(path: quiet).standing(root: "/g/Life").lastRun == nil)
    }

    @Test func captureArguments() async throws {
        let (grove, args) = try fakeGrove()
        try await GroveCommand(path: grove).capture(root: "/g/My Life", text: "two words\nand a line")
        #expect(
            try String(contentsOf: args, encoding: .utf8)
                == "--graph\n/g/My Life\ncapture\n--tell\n--text\ntwo words\nand a line\n")
    }

    @Test func captureFileArguments() async throws {
        let (grove, args) = try fakeGrove(stdout: #"{"path":"Inbox/a.pdf","id":"x"}"#)
        try await GroveCommand(path: grove).captureFile(root: "/g/My Life", path: "/s/a b.pdf", note: "the jig")
        #expect(
            try String(contentsOf: args, encoding: .utf8) == "--graph\n/g/My Life\ncapture\n--tell\n/s/a b.pdf\n--note\nthe jig\n")
        let (bare, bareArgs) = try fakeGrove()
        try await GroveCommand(path: bare).captureFile(root: "/g/Life", path: "/s/a", note: nil)
        #expect(try String(contentsOf: bareArgs, encoding: .utf8) == "--graph\n/g/Life\ncapture\n--tell\n/s/a\n")
    }

    @Test func failureCarriesStderr() async throws {
        let (grove, _) = try fakeGrove(exit: 2, stderr: "inbox is full")
        await #expect(throws: ToolError("inbox is full")) {
            try await GroveCommand(path: grove).capture(root: "/g/Life", text: "x")
        }
        let (silent, _) = try fakeGrove(exit: 3)
        await #expect(throws: ToolError("grove ended with code 3")) {
            try await GroveCommand(path: silent).capture(root: "/g/Life", text: "x")
        }
    }

    @Test func bigOutputDoesNotStall() async throws {
        let (grove, _) = try fakeGrove()
        // Fills stderr's pipe well past its buffer before exiting.
        let noisy = grove.deletingLastPathComponent().appendingPathComponent("noisy")
        try "#!/bin/sh\nhead -c 300000 /dev/zero | tr '\\0' x >&2\nexit 1\n".write(to: noisy, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: noisy.path)
        await #expect(throws: ToolError.self) {
            try await GroveCommand(path: noisy).capture(root: "/g/Life", text: "x")
        }
    }
}

@Test func keysAreNamedByModifiersThenKey() {
    #expect(keyName(keyCode: 49, modifiers: shiftKey | optionKey, fallback: " ") == "⌥⇧Space")
    #expect(keyName(keyCode: 96, modifiers: cmdKey | controlKey | shiftKey | optionKey, fallback: "") == "⌃⌥⇧⌘F5")
    #expect(keyName(keyCode: 0, modifiers: cmdKey, fallback: "a") == "⌘A")
}

@Test func linkScriptQuotesTheShellAndThenAppleScript() {
    let grove = URL(fileURLWithPath: "/Apps/My \"G'rove\".app/Contents/Helpers/grove")

    let script = GroveCommand.linkScript(grove: grove)

    #expect(
        script
            == #"do shell script "mkdir -p /usr/local/bin && ln -sfn '/Apps/My \"G'\\''rove\".app/Contents/Helpers/grove' /usr/local/bin/grove && ln -sfn '/Apps/My \"G'\\''rove\".app/Contents/Helpers/upheap' /usr/local/bin/upheap" with administrator privileges"#
    )
}
