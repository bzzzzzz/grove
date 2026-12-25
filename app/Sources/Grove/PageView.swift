import AppKit
import GroveCore
import WebKit

/// What a page's view hands on to the app.
@MainActor
struct PageActions {
    var openNewWindow: (URL) -> Void
    /// Opens a link that isn't the page's in the person's browser.
    var openElsewhere: (URL) -> Void
    var setUp: () -> Void
}

/// An extension's page in a web view, or why it isn't there. The page has no way to call the app: no script message
/// handler is added. The app calls only Grove's own page, to have it show another (`PageWindow.go`).
@MainActor
final class PageView: NSView {
    let page: Page
    let web: WKWebView
    private let actions: PageActions
    private let downloads: Downloads
    private let note = NSTextField(wrappingLabelWithString: "")
    private let button = NSButton(title: "", target: nil, action: nil)
    private let find = NSSearchField()
    private let findBar = NSStackView()
    private let column = NSStackView()
    private let failure = NSStackView()

    init(page: Page, actions: PageActions, downloads: Downloads, store: WKWebsiteDataStore = .default()) {
        self.page = page
        self.actions = actions
        self.downloads = downloads
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = store
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        // It looks addresses up elsewhere, and only pages of this Mac load.
        configuration.preferences.isFraudulentWebsiteWarningEnabled = false
        web = WKWebView(frame: .zero, configuration: configuration)
        super.init(frame: NSRect(x: 0, y: 0, width: 1100, height: 760))
        web.navigationDelegate = self
        web.uiDelegate = self
        web.allowsBackForwardNavigationGestures = true
        // A preview would load a link of any site in the app.
        web.allowsLinkPreview = false

        find.placeholderString = "Find in the page"
        find.target = self
        find.action = #selector(findNext)
        find.delegate = self
        find.sendsWholeSearchString = true
        findBar.addArrangedSubview(find)
        findBar.edgeInsets = NSEdgeInsets(top: 6, left: 12, bottom: 6, right: 12)
        findBar.isHidden = true

        button.target = self
        button.action = #selector(remedy)
        note.alignment = .center
        note.isSelectable = true
        note.preferredMaxLayoutWidth = 420
        failure.setViews([note, button], in: .center)
        failure.orientation = .vertical
        failure.spacing = 14

        column.orientation = .vertical
        column.spacing = 0
        column.setViews([findBar, web], in: .top)
        for view in [column, failure] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            column.topAnchor.constraint(equalTo: topAnchor), column.bottomAnchor.constraint(equalTo: bottomAnchor),
            column.leadingAnchor.constraint(equalTo: leadingAnchor),
            column.trailingAnchor.constraint(equalTo: trailingAnchor),
            web.widthAnchor.constraint(equalTo: column.widthAnchor),
            failure.centerXAnchor.constraint(equalTo: centerXAnchor),
            failure.centerYAnchor.constraint(equalTo: centerYAnchor),
            note.widthAnchor.constraint(lessThanOrEqualToConstant: 420),
        ])
        page.onLoad = { [weak self] url in self?.web.load(URLRequest(url: url)) }
        page.onChange = { [weak self] in self?.update() }
        update()
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    /// Where the page is now, as `--path` takes it.
    var path: String? { page.place(at: web.url) }

    private func update() {
        switch page.state {
        case .opening:
            // Opened again, the page stays until the new one is there.
            column.isHidden = web.url == nil || column.isHidden
            note.stringValue = "Opening \(page.title)…"
            button.isHidden = true
        case .open: column.isHidden = false
        case .failed(let why, let remedy):
            column.isHidden = true
            note.stringValue = why
            button.title = remedy.title
            button.isHidden = false
        }
        failure.isHidden = !column.isHidden
    }

    @objc private func remedy() {
        guard case .failed(_, let remedy) = page.state else { return }
        switch remedy {
        case .turnOn: Task { await page.turnOn() }
        case .tryAgain: Task { await page.tryAgain() }
        case .setUp: Task { if await page.needsSetup() { actions.setUp() } }
        }
    }

    // MARK: finding

    func showFind() {
        findBar.isHidden = false
        window?.makeFirstResponder(find)
    }

    @objc func findNext() { look(backwards: false) }
    func findPrevious() { look(backwards: true) }

    private func look(backwards: Bool) {
        guard !find.stringValue.isEmpty else { return }
        let configuration = WKFindConfiguration()
        configuration.backwards = backwards
        web.find(find.stringValue, configuration: configuration) { result in
            if !result.matchFound { NSSound.beep() }
        }
    }

    // MARK: where a navigation goes

    /// Does what isn't loading; whether it is to be loaded, or downloaded, here.
    private func take(_ step: PageOrigin.Step, _ url: URL) -> WKNavigationActionPolicy {
        switch step {
        case .load: return .allow
        case .download: return .download
        case .newWindow: actions.openNewWindow(url)
        case .browser: actions.openElsewhere(url)
        case .drop: break
        }
        return .cancel
    }
}

extension PageView: NSSearchFieldDelegate {
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(cancelOperation(_:)) else { return false }
        findBar.isHidden = true
        window?.makeFirstResponder(web)
        return true
    }
}

extension PageView: WKNavigationDelegate {
    func webView(
        _ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationActionPolicy) -> Void
    ) {
        guard let url = action.request.url, let origin = page.origin else { return decisionHandler(.cancel) }
        let place: PageOrigin.Place =
            switch action.targetFrame?.isMainFrame {
            case true?: .page
            case false?: .frame
            case nil: .newWindow
            }
        let step = origin.step(
            to: url, in: place, isClick: action.navigationType == .linkActivated,
            isDownload: action.shouldPerformDownload)
        decisionHandler(take(step, url))
    }

    func webView(
        _ webView: WKWebView, decidePolicyFor response: WKNavigationResponse,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationResponsePolicy) -> Void
    ) {
        let http = response.response as? HTTPURLResponse
        if response.isForMainFrame {
            guard let url = response.response.url, page.origin?.contains(url) == true else {
                return decisionHandler(.cancel)
            }
            if let http, !page.shows(status: http.statusCode, of: url) { return decisionHandler(.cancel) }
        }
        let disposition = http?.value(forHTTPHeaderField: "Content-Disposition") ?? ""
        let isAttachment = disposition.lowercased().hasPrefix("attachment")
        decisionHandler(isAttachment || !response.canShowMIMEType ? .download : .allow)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        downloads.take(download, from: page.origin, in: window)
    }

    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        downloads.take(download, from: page.origin, in: window)
    }

    func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error
    ) {
        let error = error as NSError
        // Another one took its place, or it became a download or was cancelled here (WebKit's "frame load interrupted").
        if error.domain == NSURLErrorDomain && error.code == NSURLErrorCancelled { return }
        if error.domain == "WebKitErrorDomain" && error.code == 102 { return }
        let url = error.userInfo[NSURLErrorFailingURLErrorKey] as? URL
        Task { await page.loadFailed(error.localizedDescription, url: url) }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        let url = web.url
        Task { await page.loadFailed("its page ended unexpectedly", url: url) }
    }
}

extension PageView: WKUIDelegate {
    /// `window.open`, and what else asks for a window. The page gets no hold of the window it opens.
    func webView(
        _ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for action: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        if let url = action.request.url, let origin = page.origin {
            _ = take(origin.step(to: url, in: .newWindow), url)
        }
        return nil
    }

    func webView(
        _ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable () -> Void
    ) {
        ask(message, buttons: ["OK"]) { _ in completionHandler() }
    }

    func webView(
        _ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable (Bool) -> Void
    ) {
        ask(message, buttons: ["OK", "Cancel"], completionHandler)
    }

    func webView(
        _ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?,
        initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor @Sendable (String?) -> Void
    ) {
        let field = NSTextField(string: defaultText ?? "")
        field.frame = NSRect(x: 0, y: 0, width: 260, height: 24)
        ask(prompt, buttons: ["OK", "Cancel"], field: field) { completionHandler($0 ? field.stringValue : nil) }
    }

    /// Asks in a sheet; true for the first button. Without a window nobody can be asked.
    private func ask(
        _ message: String, buttons: [String], field: NSTextField? = nil, _ done: @escaping @MainActor (Bool) -> Void
    ) {
        guard let window else { return done(false) }
        let alert = NSAlert()
        alert.messageText = page.title
        alert.informativeText = message
        for button in buttons { alert.addButton(withTitle: button) }
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { done($0 == .alertFirstButtonReturn) }
    }

    func webView(
        _ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters, initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor @Sendable ([URL]?) -> Void
    ) {
        guard let window else { return completionHandler(nil) }
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.canChooseFiles = true
        panel.beginSheetModal(for: window) { completionHandler($0 == .OK ? panel.urls : nil) }
    }
}

/// Saves what pages offer as files, also after their window was closed.
@MainActor
final class Downloads: NSObject, WKDownloadDelegate {
    private struct Going {
        var origin: PageOrigin?
        weak var window: NSWindow?
        var file: URL?
    }

    private let folder: URL
    private var going: [ObjectIdentifier: (download: WKDownload, state: Going)] = [:]

    init(folder: URL = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask)[0]) {
        self.folder = folder
    }

    func take(_ download: WKDownload, from origin: PageOrigin?, in window: NSWindow?) {
        going[ObjectIdentifier(download)] = (download, Going(origin: origin, window: window))
        download.delegate = self
    }

    func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
        completionHandler: @escaping @MainActor @Sendable (URL?) -> Void
    ) {
        let taken = going.values.compactMap { $0.state.file?.lastPathComponent }
        let name = downloadName(suggestedFilename) { name in
            taken.contains(name)
                || FileManager.default.fileExists(atPath: folder.appendingPathComponent(name).path)
        }
        let file = folder.appendingPathComponent(name)
        going[ObjectIdentifier(download)]?.state.file = file
        completionHandler(file)
    }

    func download(
        _ download: WKDownload, willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
        decisionHandler: @escaping @MainActor @Sendable (WKDownload.RedirectPolicy) -> Void
    ) {
        let origin = going[ObjectIdentifier(download)]?.state.origin
        decisionHandler(request.url.map { origin?.contains($0) == true } == true ? .allow : .cancel)
    }

    func downloadDidFinish(_ download: WKDownload) {
        guard let done = going.removeValue(forKey: ObjectIdentifier(download))?.state, let file = done.file else { return }
        done.window?.subtitle = "Saved \(file.lastPathComponent) to Downloads"
        // The Downloads folder in the Dock bounces.
        DistributedNotificationCenter.default().post(
            name: Notification.Name("com.apple.DownloadFileFinished"), object: file.path)
    }

    func download(_ download: WKDownload, didFailWithError error: any Error, resumeData: Data?) {
        let failed = going.removeValue(forKey: ObjectIdentifier(download))?.state
        failed?.window?.subtitle = "The download failed: \(error.localizedDescription)"
    }
}
