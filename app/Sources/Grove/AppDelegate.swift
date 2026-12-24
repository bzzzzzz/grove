import AppKit
import OSLog
import GroveCore
import GroveTools
import UserNotifications

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    private var core: Core!
    private var bar: Bar!
    private var shortcut: Shortcut!
    private var missing: MissingWindow!
    private var menu: StatusMenu!
    private var extensions: Extensions!
    private var settings: SettingsWindow!
    private var pages: PageWindows!
    private var notices: NoticeFolder?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let tools = GroveCommand()
        core = Core(tools: tools, folder: support.appendingPathComponent("Grove"))
        bar = Bar(core: core)
        shortcut = Shortcut { [bar] in
            guard let bar else { return }
            if bar.isVisible { bar.close() } else { bar.show() }
        }
        missing = MissingWindow(core: core)
        extensions = Extensions(tools: tools)
        let terminal = Terminal { try tools.terminalFile($0) }
        settings = SettingsWindow(shortcut: shortcut, core: core, extensions: extensions, terminal: terminal)
        pages = PageWindows(tools: tools, core: core, extensions: extensions, terminal: terminal)
        menu = StatusMenu(
            core: core, bar: bar, shortcut: shortcut, missing: missing, settings: settings,
            extensions: extensions, pages: pages, terminal: terminal)
        extensions.onChange = { [menu, settings] in
            menu?.update()
            settings?.updateExtensions()
        }
        core.onChange = { [bar, menu] in
            bar?.update()
            menu?.update()
        }
        bar.update()
        menu.update()
        askToNotify()
        core.resumeAtLaunch()
        Task {
            await core.refresh()
            // Only when nothing can be captured; the rest is said in the menu.
            if core.cannotWork { missing.show() }
            // First, as a notice shows its extension's title.
            await extensions.refresh()
            if notices?.watch() == false { log.error("the folder of the notices can't be watched") }
            // Also after a review in the browser or a terminal, or something filed that Grove didn't send.
            while true {
                await core.refreshCounts()
                await extensions.refresh(status: true)
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    /// Asks once to show alerts. If refused, macOS shows none, and the notices are taken all the same.
    private func askToNotify() {
        // Run from a bare executable (swift run) there is no bundle to notify for, and the notices are left to Grove.app.
        guard Bundle.main.bundleIdentifier != nil else { return }
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        center.requestAuthorization(options: [.alert]) { allowed, error in
            if !allowed { log.error("notifications not allowed: \(String(describing: error), privacy: .public)") }
        }
        notices = NoticeFolder(folder: NoticeFolder.standard) { [weak self] in self?.show($0) }
    }

    private func show(_ notices: [Notice]) {
        notices.forEach(show)
        // They may be of something that waits now.
        Task { await core.refreshCounts() }
    }

    private func show(_ notice: Notice) {
        let content = UNMutableNotificationContent()
        content.title = notice.title
        content.subtitle = extensions[notice.sender]?.title ?? ""
        content.body = notice.body
        var info = ["sender": notice.sender]
        info["open"] = notice.open
        info["reveal"] = notice.reveal
        content.userInfo = info
        let request = UNNotificationRequest(identifier: notice.identifier, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request) { error in
            if let error { log.error("cannot notify: \(error, privacy: .public)") }
        }
    }

    /// Shows a notice also while Grove is the frontmost app.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        .banner
    }

    /// A click on a notice: opens the extension's page, or shows the file in the Finder.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo as? [String: String] ?? [:]
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier, let sender = info["sender"] else {
            return
        }
        await follow(Notice(sender: sender, title: "", open: info["open"], reveal: info["reveal"]))
    }

    private func follow(_ notice: Notice) async {
        // The click may have started Grove.
        if core.graphs.isEmpty { await core.refresh() }
        switch notice.target(in: core.graphs) {
        case .page(let name, let path):
            if extensions[name] == nil { await extensions.refresh() }
            if extensions[name]?.hasPage == true { pages.show(name, at: path) }
        case .file(let file): NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: file)])
        case .folder(let folder): NSWorkspace.shared.open(URL(fileURLWithPath: folder))
        case nil: break
        }
    }
}

private let log = Logger(subsystem: "org.typed-graph.grove", category: "notices")
