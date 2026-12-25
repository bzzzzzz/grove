import AppKit
import GroveCore
import GroveTools

/// The status item in the menu bar and its menu, built each time it opens.
@MainActor
final class StatusMenu: NSObject, NSMenuDelegate {
    private let core: Core
    private let bar: Bar
    private let shortcut: Shortcut
    private let missing: MissingWindow
    private let settings: SettingsWindow
    private let extensions: Extensions
    private let pages: PageWindows
    private let terminal: Terminal
    private static let warning = NSImage(
        systemSymbolName: "exclamationmark.triangle", accessibilityDescription: "Grove")
    /// Grove's tree, or a symbol when the program runs outside its app and so has no resources.
    private static let tree: NSImage? = {
        guard let image = NSImage(named: "MenuBar") else {
            return NSImage(systemSymbolName: "tray.and.arrow.down", accessibilityDescription: "Grove")
        }
        image.isTemplate = true
        image.accessibilityDescription = "Grove"
        return image
    }()
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)

    init(
        core: Core, bar: Bar, shortcut: Shortcut, missing: MissingWindow, settings: SettingsWindow,
        extensions: Extensions, pages: PageWindows, terminal: Terminal
    ) {
        self.core = core
        self.bar = bar
        self.shortcut = shortcut
        self.missing = missing
        self.settings = settings
        self.extensions = extensions
        self.pages = pages
        self.terminal = terminal
        super.init()
        item.button?.imagePosition = .imageLeft
        // The icon's window takes drops, so a click never passes through drop code on its way to the menu.
        item.button?.window?.registerForDraggedTypes(Pasteboards.dragTypes)
        item.button?.window?.delegate = self
        let menu = NSMenu()
        menu.delegate = self
        item.menu = menu
        update()
    }

    /// The icon, and the number of what waits beside it.
    func update() {
        let failing = !core.failedCaptures.isEmpty
        item.button?.image = failing ? Self.warning : Self.tree
        let attention = core.attention + extensions.attention
        item.button?.title = attention > 0 ? " \(attention)" : ""
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        if !core.missing.isEmpty {
            let line = menu.addItem(
                withTitle: "⚠ Grove is missing something…", action: #selector(showMissing), keyEquivalent: "")
            line.target = self
            menu.addItem(.separator())
        }
        let keys = shortcut.keys
        let new = menu.addItem(withTitle: "New capture", action: #selector(newCapture), keyEquivalent: keys.equivalent ?? "")
        new.keyEquivalentModifierMask = keys.flags
        new.target = self
        if !core.graphs.isEmpty {
            menu.addItem(.separator())
            for graph in core.graphs { addLine(for: graph, to: menu) }
        }
        let lines = extensions.lines
        if !lines.isEmpty {
            menu.addItem(.separator())
            for line in lines { addLine(for: line, to: menu) }
        }
        let failed = core.failedCaptures
        if !failed.isEmpty {
            menu.addItem(.separator())
            for capture in failed { addLine(for: capture, to: menu) }
        }
        if shortcut.taken {
            menu.addItem(
                withTitle: "\(keys.label) are taken by another app: change them in Settings", action: nil,
                keyEquivalent: ""
            ).isEnabled = false
        }
        menu.addItem(.separator())
        menu.addItem(withTitle: "Settings…", action: #selector(showSettings), keyEquivalent: ",").target = self
        menu.addItem(withTitle: "Quit Grove", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        Task { await core.refreshCounts() }
        Task { await extensions.refresh(status: true) }
    }

    private func addLine(for line: ExtensionLine, to menu: NSMenu) {
        let item: NSMenuItem
        switch line {
        case .page(let name, let title):
            item = menu.addItem(withTitle: title, action: #selector(openPage(_:)), keyEquivalent: "")
            item.representedObject = name
        case .action(let title, let arguments, let isUnder):
            item = menu.addItem(withTitle: title, action: #selector(runInTerminal(_:)), keyEquivalent: "")
            item.representedObject = arguments
            item.indentationLevel = isUnder ? 1 : 0
        }
        item.target = self
    }

    private func addLine(for graph: Graph, to menu: NSMenu) {
        let line = menu.addItem(withTitle: "", action: nil, keyEquivalent: "")
        guard graph.usable else {
            line.title = "\(graph.name): can't be used"
            line.isEnabled = false
            return
        }
        switch core.standing(of: graph.root) {
        case nil:
            line.title = "\(graph.name): counting…"
            line.isEnabled = false
        case .failure(let error):
            line.title = "\(graph.name): can't tell: \(cut(error.message))"
            line.isEnabled = false
        case .success(let standing):
            var title = "\(graph.name): " + (standing.toGoOver > 0 ? "\(standing.toGoOver) to go over" : "nothing")
            if standing.waiting > 0 {
                title += " · \(standing.waiting) waiting"
                if standing.destination == .nothingSent { title += " · no classifier" }
            }
            if let last = standing.lastRun { title += " · last run: \(cut(last))" }
            line.title = title
            if standing.toGoOver > 0 {
                line.action = #selector(openReview(_:))
                line.target = self
                line.representedObject = graph
            } else {
                line.isEnabled = false
            }
        }
    }

    private func addLine(for capture: Capture, to menu: NSMenu) {
        let why = capture.why ?? ""
        let line = menu.addItem(
            withTitle: "⚠ \(capture.title) wasn't captured: \(cut(why))", action: nil, keyEquivalent: "")
        line.toolTip = why
        let actions = NSMenu()
        for (title, action) in [
            ("Try again", #selector(retry(_:))), ("Put in the bar", #selector(putInBar(_:))),
            ("Throw away", #selector(throwAway(_:))),
        ] {
            let entry = actions.addItem(withTitle: title, action: action, keyEquivalent: "")
            entry.target = self
            entry.representedObject = capture.id
        }
        line.submenu = actions
    }

    @objc private func showMissing() {
        missing.show()
    }

    @objc private func showSettings() {
        settings.show()
    }

    @objc private func newCapture() {
        bar.show()
    }

    @objc private func openPage(_ sender: NSMenuItem) {
        if let name = sender.representedObject as? String { pages.show(name) }
    }

    @objc private func runInTerminal(_ sender: NSMenuItem) {
        if let arguments = sender.representedObject as? [String] { terminal.run(arguments) }
    }

    @objc private func openReview(_ sender: NSMenuItem) {
        guard let graph = sender.representedObject as? Graph else { return }
        pages.show(graph.reviewer, at: graph.reviewPath)
    }

    @objc private func retry(_ sender: NSMenuItem) {
        if let id = sender.representedObject as? UUID { core.retry(id: id) }
    }

    @objc private func putInBar(_ sender: NSMenuItem) {
        guard let id = sender.representedObject as? UUID else { return }
        core.putInBar(id: id)
        bar.show()
    }

    @objc private func throwAway(_ sender: NSMenuItem) {
        if let id = sender.representedObject as? UUID { core.throwAway(id: id) }
    }
}

/// A window passes the drags it gets on to its delegate.
extension StatusMenu: NSWindowDelegate, NSDraggingDestination {
    func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        Pasteboards.canTake(sender.draggingPasteboard) ? .copy : []
    }

    func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        bar.drop(sender.draggingPasteboard)
    }
}
