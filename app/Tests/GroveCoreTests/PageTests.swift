import Foundation
import Testing
import GroveCore

@Suite struct PageOriginTests {
    let origin = PageOrigin(of: URL(string: "http://127.0.0.1:4871/g")!)!

    @Test func onlyAnAddressOnThisMacWithAPortIsAPage() {
        for good in ["http://127.0.0.1:4871", "http://localhost:80/a?b#c"] {
            #expect(PageOrigin(of: URL(string: good)!) != nil, "\(good)")
        }
        for bad in [
            "https://127.0.0.1:4871/", "http://127.0.0.1/", "http://127.0.0.2:4871/", "http://localhost.evil.com:80/",
            "http://127.0.0.1.evil.com:80/", "http://evil.com:4871/", "http://a@127.0.0.1:4871/",
            "http://127.0.0.1:4871@evil.com:80/", "http://[::1]:4871/", "file:///etc/hosts", "127.0.0.1:4871",
        ] {
            #expect(URL(string: bad).flatMap { PageOrigin(of: $0) } == nil, "\(bad)")
        }
    }

    @Test func whatBecomesOfEachNavigation() {
        typealias Case = (String, PageOrigin.Place, PageOrigin.Step)
        let cases: [Case] = [
            ("http://127.0.0.1:4871/x", .page, .load), ("http://localhost:4871/x", .page, .browser),
            ("http://127.0.0.1:4872/x", .page, .browser), ("https://127.0.0.1:4871/x", .page, .browser),
            ("https://example.com/", .page, .browser), ("mailto:a@example.com", .page, .browser),
            ("file:///etc/hosts", .page, .drop), ("x-apple.systempreferences:a", .page, .drop),
            ("javascript:1", .page, .drop), ("data:text/html,a", .page, .drop), ("about:blank", .page, .drop),
            ("http://127.0.0.1:4871/x", .newWindow, .newWindow), ("https://example.com/", .newWindow, .browser),
            ("about:blank", .newWindow, .drop), ("file:///etc/hosts", .newWindow, .drop),
            ("http://127.0.0.1:4871/frame", .frame, .load), ("data:text/html,a", .frame, .load),
            ("about:srcdoc", .frame, .load), ("https://example.com/", .frame, .drop), ("ssh://a", .frame, .drop),
        ]
        for (url, place, step) in cases { #expect(origin.step(to: URL(string: url)!, in: place) == step, "\(url)") }
        #expect(origin.step(to: URL(string: "https://example.com/")!, in: .frame, isClick: true) == .browser)
    }

    @Test func onlyThePagesOwnFilesAreDownloaded() {
        let cases: [(String, PageOrigin.Step)] = [
            ("http://127.0.0.1:4871/a.zip", .download), ("blob:http://127.0.0.1:4871/1", .download),
            ("data:text/plain,a", .download), ("https://example.com/a.zip", .browser), ("file:///etc/hosts", .drop),
        ]
        for (url, step) in cases {
            #expect(origin.step(to: URL(string: url)!, in: .page, isDownload: true) == step, "\(url)")
        }
    }

    @Test func grovesOwnPageShowsTheOthersInItsFramesAlone() {
        var own = origin
        own.holdsPages = true
        let other = URL(string: "http://127.0.0.1:4872/x")!
        #expect(own.step(to: other, in: .frame) == .load)
        #expect(own.step(to: other, in: .frame, isDownload: true) == .download)
        #expect(own.step(to: other, in: .page) == .browser)
        #expect(own.step(to: other, in: .newWindow) == .browser)
        for bad in ["https://example.com/", "http://127.0.0.2:4872/", "file:///etc/hosts"] {
            #expect(own.step(to: URL(string: bad)!, in: .frame) == .drop, "\(bad)")
        }
        #expect(OwnPage.path(to: "browse", at: "/g/Life") == "/browse/g/Life")
        #expect(OwnPage.path(to: "browse", at: nil) == "/browse")
        #expect(OwnPage.path(to: "home", at: nil) == "/")
    }

    @Test func aPathKeepsWhatFollowsIt() {
        #expect(origin.path(of: URL(string: "http://127.0.0.1:4871/g/a%20b?q=%26#h")!) == "/g/a%20b?q=%26#h")
        #expect(origin.path(of: URL(string: "http://127.0.0.1:4871")!) == "/")
        #expect(origin.path(of: URL(string: "http://127.0.0.1:4872/a")!) == nil)
    }

    @Test func aDownloadNeverTakesANameThatIsThere() {
        let there = ["a.pdf", "a 2.pdf", "notes"]
        #expect(downloadName("b.pdf", isTaken: there.contains) == "b.pdf")
        #expect(downloadName("a.pdf", isTaken: there.contains) == "a 3.pdf")
        #expect(downloadName("notes", isTaken: there.contains) == "notes 2")
        #expect(downloadName("../../.zshrc", isTaken: there.contains) == "-..-.zshrc")
        #expect(downloadName("..", isTaken: there.contains) == "download")
    }
}

@MainActor
@Suite struct PageTests {
    let tools = FakeExtensions()

    /// A page of the extension given, and the addresses it has had loaded.
    final class Loaded { var urls: [String] = [] }

    func page(_ one: Extension) -> (Page, Loaded) {
        tools.list = [one]
        let page = Page(tools: tools, name: one.name, title: one.title, pollEvery: .milliseconds(1))
        let loaded = Loaded()
        page.onLoad = { loaded.urls.append($0.absoluteString) }
        return (page, loaded)
    }

    let running = Extension(name: "a", title: "A", hasPage: true, isOn: true, state: .running)

    @Test func opensWhatUrlPrints() async {
        let (page, loaded) = page(running)
        tools.addresses = [.success("http://127.0.0.1:4871/x?code=1\n")]
        await page.open(at: "/x")
        #expect(loaded.urls == ["http://127.0.0.1:4871/x?code=1"])
        #expect(page.state == .open)
        #expect(tools.paths == ["/x"])
    }

    @Test func doesntOpenAnAddressElsewhere() async {
        for address in ["https://example.com/", "http://127.0.0.1:1/\nhttp://127.0.0.1:2/", ""] {
            let (page, loaded) = page(running)
            tools.addresses = [.success(address)]
            await page.open()
            #expect(loaded.urls == [])
            #expect(page.state == .failed("A can't be opened: it gave an address that isn't on this Mac", .tryAgain))
            await #expect(throws: ToolError.self) { try await page.browserAddress(at: nil) }
        }
    }

    @Test func saysWhyThereIsNoPage() async {
        tools.addresses = [.failure(ToolError("no answer"))]
        let cases: [(Extension, Bool, String, Page.Remedy)] = [
            (Extension(name: "a", title: "A", state: .off), true, "A is off.", .turnOn),
            (
                Extension(name: "a", title: "A", state: .off, graphs: []), true,
                "A is off. Turn it on for a graph in Settings.", .tryAgain
            ),
            (
                Extension(name: "a", title: "A", setup: ["setup"], state: .needsSetup, missing: ["a token"]), true,
                "A needs setup: a token.", .setUp
            ),
            (Extension(name: "a", title: "A", state: .unusable, why: "too new"), true, "A: Can't be used: too new", .tryAgain),
            (
                Extension(name: "a", title: "A", isOn: true, state: .stopped), false,
                "A isn't running, as the service isn't: run grove serve on.", .tryAgain
            ),
            (running, true, "A can't be opened: no answer", .tryAgain),
        ]
        for (one, service, why, remedy) in cases {
            let (page, _) = page(one)
            tools.service = service
            await page.open()
            #expect(page.state == .failed(why, remedy))
        }
    }

    @Test func turningOnWaitsForTheServer() async {
        let (page, loaded) = page(Extension(name: "a", title: "A", state: .off))
        tools.addresses = [.failure(ToolError("no")), .failure(ToolError("no")), .success("http://127.0.0.1:4871/x")]
        await page.open(at: "/x")
        await page.turnOn()
        #expect(tools.done == ["enable a"])
        #expect(loaded.urls == ["http://127.0.0.1:4871/x"])
        #expect(tools.paths == ["/x", "/x", "/x"])
    }

    @Test func aRefusalToTurnOnIsSaid() async {
        let (page, _) = page(Extension(name: "a", title: "A", state: .off))
        tools.refusal = "A can't be turned on"
        await page.turnOn()
        #expect(page.state == .failed("A can't be turned on", .tryAgain))
    }

    @Test func aFailedLoadIsTriedAgainWhereItWas() async {
        let (page, _) = page(running)
        await page.open()
        await page.loadFailed("could not connect", url: URL(string: "http://127.0.0.1:4871/deep?a=1"))
        #expect(page.state == .failed("A can't be opened: could not connect", .tryAgain))
        await page.tryAgain()
        #expect(tools.paths == [nil, "/deep?a=1"])
        #expect(page.state == .open)
    }

    @Test func aLinkThatLeadsToThePageIsNoPlaceInIt() async {
        let (page, _) = page(running)
        let link = "http://127.0.0.1:4871/in?code=1"
        #expect(page.place(at: nil) == nil)
        tools.addresses = [.success(link)]
        await page.open()
        #expect(page.place(at: URL(string: link)) == nil)
        await page.open(at: "/x")
        #expect(page.place(at: URL(string: link)) == "/x")
        #expect(page.place(at: URL(string: "http://127.0.0.1:4871/y?a#b")) == "/y?a#b")
        // An address that is the place itself is one, also with more after it.
        tools.addresses = [.success("http://127.0.0.1:4871/x")]
        await page.open(at: "/x")
        #expect(page.place(at: URL(string: "http://127.0.0.1:4871/x#h")) == "/x#h")
    }

    @Test func setUpAlreadyOpensThePage() async {
        let (page, loaded) = page(Extension(name: "a", title: "A", setup: ["setup"], state: .needsSetup))
        tools.addresses = [.failure(ToolError("no")), .success("http://127.0.0.1:4871/x")]
        await page.open(at: "/x")
        #expect(await page.needsSetup())
        #expect(loaded.urls == [])
        tools.list = [running]
        #expect(await !page.needsSetup())
        #expect(loaded.urls == ["http://127.0.0.1:4871/x"])
        #expect(page.state == .open)
    }

    @Test func anEndedSessionIsRenewedOnce() async throws {
        let (page, loaded) = page(running)
        tools.addresses = [.success("http://127.0.0.1:4871/in?code=1"), .success("http://127.0.0.1:4871/in?code=2")]
        await page.open(at: "/x")
        let deep = URL(string: "http://127.0.0.1:4871/deep")!
        #expect(page.shows(status: 200, of: deep))
        #expect(!page.shows(status: 401, of: deep))
        while loaded.urls.count < 2 { await Task.yield() }
        #expect(tools.paths == ["/x", "/deep"])
        #expect(loaded.urls.last == "http://127.0.0.1:4871/in?code=2")
        // Refused again, what it says is shown.
        #expect(page.shows(status: 401, of: deep))
        #expect(page.shows(status: 500, of: deep))
        // A link that was used isn't a place to come back to.
        #expect(page.shows(status: 200, of: deep))
        #expect(!page.shows(status: 403, of: URL(string: "http://127.0.0.1:4871/in?code=2")!))
        while loaded.urls.count < 3 { await Task.yield() }
        #expect(tools.paths.last == "/deep")
    }
}
