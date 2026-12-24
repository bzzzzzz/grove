import Foundation
import GroveCore
import Testing

@testable import GroveTools

@Suite @MainActor struct NoticeTests {
    private let files = FileManager.default

    private func folder() throws -> URL {
        let url = files.temporaryDirectory.appendingPathComponent("notices-\(UUID().uuidString)/notices")
        try files.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    /// As `grove notify` does: written aside and then moved.
    private func leave(_ text: String, as name: String, in folder: URL) throws {
        let new = folder.appendingPathComponent(".new-\(name)")
        try text.write(to: new, atomically: false, encoding: .utf8)
        try files.moveItem(at: new, to: folder.appendingPathComponent(name))
    }

    @Test func noticesAreTakenOnceInOrder() throws {
        let folder = try folder()
        try leave(#"{"extension":"b","title":"Second"}"#, as: "2.json", in: folder)
        try leave(
            #"{"extension":"a","title":"First","body":"x","open":"/i/1","key":"UP-1","new":1}"#, as: "1.json", in: folder)

        let taken = NoticeFolder.take(from: folder)
        #expect(
            taken == [
                Notice(sender: "a", title: "First", body: "x", open: "/i/1", key: "UP-1"),
                Notice(sender: "b", title: "Second"),
            ])
        #expect(taken[0].identifier == "a:UP-1")
        #expect(taken[1].identifier != taken[1].identifier)
        #expect(NoticeFolder.take(from: folder).isEmpty)
    }

    @Test func whatIsNoNoticeIsDeletedAndNotShown() throws {
        let folder = try folder()
        let bad = [
            "{", #"{"title":"no extension"}"#, #"{"extension":"a","title":""}"#,
            #"{"extension":"a","title":"t","open":"//host"}"#, #"{"extension":"a","title":"t","open":"/\\host"}"#,
            #"{"extension":"a","title":"t","open":"http://host"}"#,
            #"{"extension":"a","title":"\#(String(repeating: "x", count: 70_000))"}"#,
        ]
        for (number, text) in bad.enumerated() { try leave(text, as: "\(number).json", in: folder) }
        let elsewhere = folder.deletingLastPathComponent().appendingPathComponent("mine.json")
        try #"{"extension":"a","title":"t"}"#.write(to: elsewhere, atomically: true, encoding: .utf8)
        try files.createSymbolicLink(at: folder.appendingPathComponent("link.json"), withDestinationURL: elsewhere)
        try "half".write(to: folder.appendingPathComponent(".new-x"), atomically: false, encoding: .utf8)

        #expect(NoticeFolder.take(from: folder).isEmpty)
        #expect(try files.contentsOfDirectory(atPath: folder.path) == [".new-x"])
        #expect(files.fileExists(atPath: elsewhere.path))
    }

    @Test func oneThatWaitedForMoreThanADayIsDeletedUnshown() throws {
        let folder = try folder()
        try leave(#"{"extension":"a","title":"t"}"#, as: "1.json", in: folder)

        #expect(NoticeFolder.take(from: folder, now: Date().addingTimeInterval(25 * 3600)).isEmpty)
        #expect(try files.contentsOfDirectory(atPath: folder.path).isEmpty)
    }

    @Test func aWatchedFolderIsMadeAndTellsOfWhatWaitsAndWhatComes() async throws {
        let folder = files.temporaryDirectory.appendingPathComponent("notices-\(UUID().uuidString)/state/notices")
        var titles: [String] = []
        let watched = NoticeFolder(folder: folder) { titles += $0.map(\.title) }
        func wait(for count: Int) async throws {
            for _ in 0..<500 where titles.count < count { try await Task.sleep(for: .milliseconds(10)) }
        }

        #expect(watched.watch())
        let mode = try files.attributesOfItem(atPath: folder.path)[.posixPermissions] as? Int
        #expect(mode == 0o700)
        try leave(#"{"extension":"a","title":"one"}"#, as: "1.json", in: folder)
        try await wait(for: 1)
        // A new folder is watched when this one goes.
        try files.removeItem(at: folder)
        for _ in 0..<500 where !files.fileExists(atPath: folder.path) { try await Task.sleep(for: .milliseconds(10)) }
        try leave(#"{"extension":"a","title":"two"}"#, as: "2.json", in: folder)
        try await wait(for: 2)

        #expect(titles == ["one", "two"])
        #expect(try files.contentsOfDirectory(atPath: folder.path).isEmpty)
    }

    @Test func aFileIsShownOnlyWhenItIsInAGraph() throws {
        let home = files.temporaryDirectory.appendingPathComponent("graphs-\(UUID().uuidString)")
        let life = home.appendingPathComponent("Life")
        try files.createDirectory(at: life, withIntermediateDirectories: true)
        for file in ["Life/a.md", "Lifelong.md", "secret"] {
            try "x".write(to: home.appendingPathComponent(file), atomically: true, encoding: .utf8)
        }
        try files.createSymbolicLink(
            at: life.appendingPathComponent("link"), withDestinationURL: home.appendingPathComponent("secret"))
        let graphs = [Graph(name: "Life", root: life.path, usable: true)]
        func target(_ file: String) -> Notice.Target? {
            Notice(sender: "x", title: "t", reveal: "\(home.path)/\(file)").target(in: graphs)
        }

        #expect(target("Life/a.md") == .file("\(home.path)/Life/a.md"))
        #expect(target("Life/Gone/b.md") == .folder(life.path))
        for file in ["Life", "Lifelong.md", "secret", "Life/../secret", "Life/link", "Life/../gone"] {
            #expect(target(file) == nil, "\(file)")
        }
    }

    @Test func aClickOpensThePageOfTheSender() {
        func target(_ sender: String, _ open: String?) -> Notice.Target? {
            Notice(sender: sender, title: "t", open: open).target(in: [])
        }

        #expect(target("classify", "/g/My%20Life/Inbox/a") == .page(name: "classify", path: "/g/My%20Life/Inbox/a"))
        #expect(target("service", nil) == nil)
    }
}
