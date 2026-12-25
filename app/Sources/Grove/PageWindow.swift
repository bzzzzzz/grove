import AppKit
import GroveCore

/// The windows of extensions' pages. While one is open, Grove is in the app switcher and has a menu bar.
@MainActor
final class PageWindows {
    private let tools: ExtensionTools
    private let core: Core
    private let extensions: Extensions
    private let terminal: Terminal
    private let downloads = Downloads()
    private var open: [PageWindow] = []

    init(tools: ExtensionTools, core: Core, extensions: Extensions, terminal: Terminal) {
        self.tools = tools
        self.core = core
        self.extensions = extensions
        self.terminal = terminal
    }

    /// Opens an extension's page, at a path of it when one is given: in Grove's own page when that is on, else in a
    /// window of its own. A window that is open already is brought forward, and goes to the path.
    func show(_ name: String, at path: String? = nil) {
        guard name != OwnPage.name, extensions[OwnPage.name]?.isOn == true else { return showWindow(name, at: path) }
        showWindow(OwnPage.name, at: OwnPage.path(to: name, at: path))
    }

    private func showWindow(_ name: String, at path: String?) {
        if let window = open.first(where: { $0.name == name }) {
            window.comeForward()
            if path != nil || !window.isOpen { window.go(to: path) }
        } else {
            add(name, at: path)
        }
    }

    private func add(_ name: String, at path: String?) {
        let isFirst = !open.contains { $0.name == name }
        let page = Page(tools: tools, name: name, title: extensions[name]?.title ?? name)
        let window = PageWindow(
            page: page, downloads: downloads, isFirst: isFirst,
            openNewWindow: { [weak self] path in self?.add(name, at: path) },
            setUp: { [weak self] in self?.setUp(name) },
            onLeave: { [weak self] in self?.count() }, onClose: { [weak self] in self?.remove($0) })
        open.append(window)
        NSApp.setActivationPolicy(.regular)
        window.comeForward()
        window.load(path)
    }

    private func remove(_ window: PageWindow) {
        open.removeAll { $0 === window }
        if open.isEmpty { NSApp.setActivationPolicy(.accessory) }
    }

    /// Counts again what waits, as something may have been done on the page.
    private func count() {
        Task { await core.refreshCounts() }
        Task { await extensions.refresh(status: true) }
    }

    private func setUp(_ name: String) {
        Task {
            await extensions.refresh()
            if let arguments = extensions.setupArguments(name, graphs: core.graphs) { terminal.run(arguments) }
        }
    }
}

/// A window with an extension's page. It answers the menu's Reload, Back, Forward, Find and Open in Browser.
@MainActor
final class PageWindow: NSObject, NSWindowDelegate, NSMenuItemValidation {
    let name: String
    private let page: Page
    private let view: PageView
    private let window: NSWindow
    private let onLeave: () -> Void
    private let onClose: (PageWindow) -> Void

    init(
        page: Page, downloads: Downloads, isFirst: Bool, openNewWindow: @escaping (String) -> Void,
        setUp: @escaping () -> Void, onLeave: @escaping () -> Void, onClose: @escaping (PageWindow) -> Void
    ) {
        name = page.name
        self.page = page
        self.onLeave = onLeave
        self.onClose = onClose
        let actions = PageActions(
            openNewWindow: { url in
                if let path = page.origin?.path(of: url) { openNewWindow(path) }
            },
            openElsewhere: { NSWorkspace.shared.open($0) }, setUp: setUp)
        view = PageView(page: page, actions: actions, downloads: downloads)
        window = NSWindow(
            contentRect: view.frame, styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered,
            defer: false)
        super.init()
        window.title = page.title
        window.isReleasedWhenClosed = false
        window.contentMinSize = NSSize(width: 360, height: 300)
        window.contentView = view
        window.delegate = self
        window.addTitlebarAccessoryViewController(buttons())
        window.center()
        let saved = "page-\(name)"
        window.setFrameUsingName(saved)
        // A second window of the same page takes the size and is moved, and only the first is remembered.
        if isFirst {
            window.setFrameAutosaveName(saved)
        } else {
            window.setFrameOrigin(NSPoint(x: window.frame.minX + 24, y: window.frame.minY - 24))
        }
    }

    private func buttons() -> NSTitlebarAccessoryViewController {
        let all: [(String, String, Selector)] = [
            ("chevron.left", "Back", #selector(pageBack)), ("chevron.right", "Forward", #selector(pageForward)),
            ("arrow.clockwise", "Reload", #selector(reloadPage)), ("safari", "Open in Browser", #selector(openInBrowser)),
        ]
        let row = NSStackView(
            views: all.map { symbol, title, action in
                let button = NSButton(
                    image: NSImage(systemSymbolName: symbol, accessibilityDescription: title) ?? NSImage(), target: self,
                    action: action)
                button.isBordered = false
                button.toolTip = title
                return button
            })
        row.spacing = 12
        row.edgeInsets = NSEdgeInsets(top: 0, left: 8, bottom: 0, right: 12)
        row.frame.size = row.fittingSize
        let accessory = NSTitlebarAccessoryViewController()
        accessory.view = row
        accessory.layoutAttribute = .right
        return accessory
    }

    /// Whether the page is shown, rather than why it isn't.
    var isOpen: Bool { page.state == .open }

    func comeForward() {
        if window.isMiniaturized { window.deminiaturize(nil) }
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view.web)
    }

    /// Goes to a path. Grove's own page does so itself, as loading it again would lose what is half written in the others.
    func go(to path: String?) {
        guard name == OwnPage.name, isOpen, let path else { return load(path) }
        let call = "if (!window.groveShow) return false; window.groveShow(path); return true"
        view.web.callAsyncJavaScript(call, arguments: ["path": path], in: nil, in: .page) { [weak self] done in
            if (try? done.get()) as? Bool != true { self?.load(path) }
        }
    }

    func load(_ path: String?) {
        window.subtitle = ""
        Task { await page.open(at: path) }
    }

    func windowDidResignKey(_ notification: Notification) {
        onLeave()
    }

    func windowWillClose(_ notification: Notification) {
        onClose(self)
    }

    // MARK: the menu

    /// Asks for the address again, so that a session that ended is renewed too.
    @objc func reloadPage() { if isOpen { load(view.path) } else { Task { await page.tryAgain() } } }
    @objc func pageBack() { view.web.goBack() }
    @objc func pageForward() { view.web.goForward() }
    @objc func findInPage() { view.showFind() }
    @objc func findNextInPage() { view.findNext() }
    @objc func findPreviousInPage() { view.findPrevious() }

    @objc func openInBrowser() {
        let path = view.path
        Task {
            do {
                NSWorkspace.shared.open(try await page.browserAddress(at: path))
            } catch {
                window.subtitle = "It can't be opened: \(cut((error as? ToolError)?.message ?? error.localizedDescription))"
            }
        }
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        switch item.action {
        case #selector(pageBack): isOpen && view.web.canGoBack
        case #selector(pageForward): isOpen && view.web.canGoForward
        case #selector(findInPage), #selector(findNextInPage), #selector(findPreviousInPage): isOpen
        default: true
        }
    }
}

/// Runs `grove` in Terminal, for the commands that ask the person something.
@MainActor
struct Terminal {
    /// The file that runs `grove` with some arguments.
    let file: ([String]) throws -> URL

    func run(_ arguments: [String]) {
        do {
            let file = try file(arguments)
            if !NSWorkspace.shared.open(file) { throw ToolError("no app opens \(file.lastPathComponent)") }
        } catch {
            let alert = NSAlert()
            alert.messageText = "Terminal can't be opened"
            alert.informativeText = (error as? ToolError)?.message ?? error.localizedDescription
            NSApp.activate()
            alert.runModal()
        }
    }
}
