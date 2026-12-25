import Foundation

/// Where an extension's page is served: this computer, at one port.
public struct PageOrigin: Sendable, Equatable {
    public var host: String
    public var port: Int
    /// Whether it shows the pages of other ports in its frames, as Grove's own page does.
    public var holdsPages = false

    /// The origin of an address `url` printed; nil for one the app doesn't open: it must be `http`, at `127.0.0.1` or
    /// `localhost`, with a port and without a user.
    public init?(of address: URL) {
        guard address.scheme == "http", let host = address.host(percentEncoded: true),
            host == "127.0.0.1" || host == "localhost", let port = address.port, address.user == nil,
            address.password == nil
        else { return nil }
        self.host = host
        self.port = port
    }

    public func contains(_ url: URL) -> Bool {
        // A web view leaves out the port that is http's own.
        url.scheme?.lowercased() == "http" && url.host(percentEncoded: true)?.lowercased() == host
            && (url.port ?? 80) == port && url.user == nil && url.password == nil
    }

    /// Whether it is of this origin, or of a page that this one may show.
    private func shows(_ url: URL) -> Bool {
        contains(url) || holdsPages && PageOrigin(of: url)?.host == host
    }

    /// What `--path` takes to come back to an address of this origin; nil for any other.
    public func path(of url: URL) -> String? {
        guard contains(url), let parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        let path = parts.percentEncodedPath.isEmpty ? "/" : parts.percentEncodedPath
        return path + (parts.percentEncodedQuery.map { "?\($0)" } ?? "")
            + (parts.percentEncodedFragment.map { "#\($0)" } ?? "")
    }

    /// Where something wants to be loaded.
    public enum Place: Sendable {
        case page
        case frame
        case newWindow
    }

    public enum Step: Sendable, Equatable {
        case load
        case download
        case newWindow
        /// In the person's browser.
        case browser
        case drop
    }

    /// What becomes of a navigation. `isClick`: the person followed a link. `isDownload`: the page asks for a file.
    public func step(to url: URL, in place: Place, isClick: Bool = false, isDownload: Bool = false) -> Step {
        let scheme = url.scheme?.lowercased() ?? ""
        let elsewhere: Step = ["http", "https", "mailto"].contains(scheme) ? .browser : .drop
        if isDownload {
            // A page makes `blob:` and `data:` files itself.
            return shows(url) || scheme == "blob" || scheme == "data" ? .download : elsewhere
        }
        switch place {
        case .page: return contains(url) ? .load : elsewhere
        case .newWindow: return contains(url) ? .newWindow : elsewhere
        case .frame:
            if shows(url) || ["about", "data", "blob"].contains(scheme) { return .load }
            // What a frame loads by itself mustn't open the browser.
            return isClick ? elsewhere : .drop
        }
    }
}

/// Grove's own page, which holds the pages of the other extensions, each in the folder of its name: `/browse/g/Life`.
public enum OwnPage {
    public static let name = "home"

    /// Where an extension's page is in it. Without a path of its own, it is wherever it was.
    public static func path(to name: String, at path: String?) -> String {
        name == Self.name ? path ?? "/" : "/\(name)\(path ?? "")"
    }
}

/// An extension's page in a window: asks for its address, and says why when there is none.
@MainActor
public final class Page {
    public enum Remedy: Sendable, Equatable {
        case turnOn
        case setUp
        case tryAgain

        public var title: String {
            switch self {
            case .turnOn: "Turn on"
            case .setUp: "Set up…"
            case .tryAgain: "Try again"
            }
        }
    }

    public enum State: Sendable, Equatable {
        case opening
        case open
        case failed(String, Remedy)
    }

    public let name: String
    public let title: String
    public private(set) var state = State.opening
    /// Where the page is served; nil until it was opened once.
    public private(set) var origin: PageOrigin?
    /// Called with each address to load. It may work only once, so it isn't kept.
    public var onLoad: ((URL) -> Void)?
    public var onChange: (() -> Void)?

    private let tools: ExtensionTools
    private let pollEvery: Duration
    private var path: String?
    /// Counts the openings, so only the last one is shown.
    private var opening = 0
    /// The page was refused, and its address was asked for again.
    private var askedAgain = false

    public init(tools: ExtensionTools, name: String, title: String, pollEvery: Duration = .milliseconds(500)) {
        self.tools = tools
        self.name = name
        self.title = title
        self.pollEvery = pollEvery
    }

    /// Asks for the address anew and has it loaded, at a path of the page or at its start.
    public func open(at path: String? = nil) async {
        askedAgain = false
        await ask(path)
    }

    private func ask(_ path: String?) async {
        self.path = path
        opening += 1
        let started = opening
        set(.opening)
        do {
            let (url, origin) = try await address(path)
            guard started == opening else { return }
            show(url, origin)
        } catch {
            let failed = await explain(why(error))
            guard started == opening else { return }
            set(failed)
        }
    }

    /// An address for the person's browser, asked for anew, as one that was used may not work again.
    public func browserAddress(at path: String?) async throws -> URL {
        try await address(path).0
    }

    public func tryAgain() async {
        await open(at: path)
    }

    /// Turns the extension on, and opens the page once the service has started it.
    public func turnOn(attempts: Int = 20) async {
        opening += 1
        let started = opening
        set(.opening)
        do {
            try await tools.turn(name, on: true, root: nil)
        } catch {
            if started == opening { set(.failed(why(error), .tryAgain)) }
            return
        }
        var last = ""
        for _ in 0..<attempts {
            do {
                let (url, origin) = try await address(path)
                guard started == opening else { return }
                show(url, origin)
                return
            } catch { last = why(error) }
            try? await Task.sleep(for: pollEvery)
            guard started == opening else { return }
        }
        let failed = await explain(last)
        if started == opening { set(failed) }
    }

    /// The page couldn't be loaded. `url` is what was being loaded, to be tried again.
    public func loadFailed(_ why: String, url: URL? = nil) async {
        path = place(at: url)
        opening += 1
        let started = opening
        let failed = await explain(why)
        if started == opening { set(failed) }
    }

    /// The page answered: whether to show it. One that asks to sign in is opened again, once, as its session ended.
    public func shows(status: Int, of url: URL) -> Bool {
        guard status == 401 || status == 403, !askedAgain else {
            if status < 400 { askedAgain = false }
            return true
        }
        askedAgain = true
        path = place(at: url)
        Task { await ask(path) }
        return false
    }

    /// Whether the setup is still to be run. When nothing is missing any more, the page is opened instead.
    public func needsSetup() async -> Bool {
        let one = try? await tools.extensions(status: false).first { $0.name == name }
        if one?.state == .needsSetup { return true }
        await tryAgain()
        return false
    }

    /// The path of the link the last opening gave, when that isn't the place asked for but only leads to it.
    private var link: String?

    /// Where the page is at `url`, as `--path` takes it. While the link that leads there is loading, that is the place
    /// asked for: the link works once.
    public func place(at url: URL?) -> String? {
        guard let url, let place = origin?.path(of: url), url.path() != link else { return path }
        return place
    }

    private func show(_ url: URL, _ origin: PageOrigin) {
        self.origin = origin
        link = origin.path(of: url) == (path ?? "/") ? nil : url.path()
        set(.open)
        onLoad?(url)
    }

    private func set(_ state: State) {
        self.state = state
        onChange?()
    }

    private func address(_ path: String?) async throws -> (URL, PageOrigin) {
        let printed = try await tools.pageAddress(name, path: path)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard let url = URL(string: printed, encodingInvalidCharacters: false), var origin = PageOrigin(of: url) else {
            throw ToolError("it gave an address that isn't on this Mac")
        }
        origin.holdsPages = name == OwnPage.name
        return (url, origin)
    }

    /// Why the page isn't there and what to do, from how the extension stands; else `why`.
    private func explain(_ why: String) async -> State {
        guard let one = try? await tools.extensions(status: false).first(where: { $0.name == name }) else {
            return .failed("\(title) can't be opened: \(why)", .tryAgain)
        }
        switch one.state {
        case .needsSetup:
            return .failed(
                "\(title) needs setup: \(one.missing.joined(separator: ", ")).", one.setup.isEmpty ? .tryAgain : .setUp)
        case .off where one.graphs == nil: return .failed("\(title) is off.", .turnOn)
        case .off: return .failed("\(title) is off. Turn it on for a graph in Settings.", .tryAgain)
        case .unusable, .failing: return .failed("\(title): \(one.stateText())", .tryAgain)
        case .stopped where (try? await tools.serviceRunning()) == false:
            return .failed("\(title) isn't running, as the service isn't: run grove serve on.", .tryAgain)
        case .stopped, .running: return .failed("\(title) can't be opened: \(why)", .tryAgain)
        }
    }
}

/// The name a download is saved under: the suggested one without folders, numbered when it is taken.
public func downloadName(_ suggested: String, isTaken: (String) -> Bool) -> String {
    var name = suggested.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
    name = String(name.drop { $0 == "." || $0.isWhitespace })
    if name.isEmpty { name = "download" }
    guard isTaken(name) else { return name }
    let file = name as NSString
    let end = file.pathExtension.isEmpty ? "" : ".\(file.pathExtension)"
    return (2...).lazy.map { "\(file.deletingPathExtension) \($0)\(end)" }.first { !isTaken($0) } ?? name
}
