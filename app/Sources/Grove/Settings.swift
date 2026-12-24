import AppKit
import Carbon
import GroveCore
import GroveTools
import ServiceManagement

/// The keys that open the bar: what UserDefaults keeps, and what is registered.
struct Keys: Equatable {
    var keyCode: Int
    var modifiers: Int
    var label: String

    static let standard = Keys(
        keyCode: kVK_Space, modifiers: shiftKey | optionKey,
        label: keyName(keyCode: kVK_Space, modifiers: shiftKey | optionKey, fallback: ""))

    /// The saved keys, else the standard ones.
    static func saved() -> Keys {
        let defaults = UserDefaults.standard
        guard defaults.object(forKey: "keyCode") != nil, let label = defaults.string(forKey: "keyLabel") else {
            return .standard
        }
        return Keys(keyCode: defaults.integer(forKey: "keyCode"), modifiers: defaults.integer(forKey: "keyModifiers"), label: label)
    }

    func save() {
        let defaults = UserDefaults.standard
        defaults.set(keyCode, forKey: "keyCode")
        defaults.set(modifiers, forKey: "keyModifiers")
        defaults.set(label, forKey: "keyLabel")
    }

    /// The menu's key equivalent, for the keys that have a plain one.
    var equivalent: String? {
        let key = label.drop { "⌃⌥⇧⌘".contains($0) }
        switch key {
        case "Space": return " "
        case "Return": return "\r"
        case "Tab": return "\t"
        default: return key.count == 1 ? key.lowercased() : nil
        }
    }

    var flags: NSEvent.ModifierFlags {
        var flags: NSEvent.ModifierFlags = []
        if modifiers & controlKey != 0 { flags.insert(.control) }
        if modifiers & optionKey != 0 { flags.insert(.option) }
        if modifiers & shiftKey != 0 { flags.insert(.shift) }
        if modifiers & cmdKey != 0 { flags.insert(.command) }
        return flags
    }
}

/// The keys held now, and whether another app has them.
@MainActor
final class Shortcut {
    private(set) var keys = Keys.saved()
    private(set) var taken = false
    private let hotKey: HotKey

    init(action: @escaping @MainActor () -> Void) {
        hotKey = HotKey(action: action)
        taken = !hotKey.register(keyCode: keys.keyCode, modifiers: keys.modifiers)
    }

    /// Takes the new keys and saves them. When another app holds them, the old ones stay, and this is false.
    func change(to new: Keys) -> Bool {
        if hotKey.register(keyCode: new.keyCode, modifiers: new.modifiers) {
            keys = new
            taken = false
            new.save()
            return true
        }
        taken = !hotKey.register(keyCode: keys.keyCode, modifiers: keys.modifiers)
        return false
    }
}

/// The window with the keys, starting at sign-in, the command line and the extensions.
@MainActor
final class SettingsWindow: NSObject, NSWindowDelegate {
    private let shortcut: Shortcut
    private let window: NSWindow
    private let keysButton = NSButton(title: "", target: nil, action: nil)
    private let keysNote = NSTextField(labelWithString: "")
    private let signIn = NSButton(checkboxWithTitle: "Start Grove at sign-in", target: nil, action: nil)
    private let signInNote = NSTextField(labelWithString: "")
    private let commandNote = NSTextField(labelWithString: "")
    private let commandButton = NSButton(title: "Install the grove command", target: nil, action: nil)
    private let core: Core
    private let extensions: Extensions
    private let extensionsView: ExtensionsView
    private var refreshing: Task<Void, Never>?
    private var recorder: Any?
    private var signInError: String?
    private var commandError: String?

    init(shortcut: Shortcut, core: Core, extensions: Extensions, terminal: Terminal) {
        self.shortcut = shortcut
        self.core = core
        self.extensions = extensions
        extensionsView = ExtensionsView(extensions: extensions, core: core, terminal: terminal)
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 100), styleMask: [.titled, .closable],
            backing: .buffered, defer: false)
        super.init()
        window.title = "Grove Settings"
        window.isReleasedWhenClosed = false
        window.delegate = self
        keysButton.target = self
        keysButton.action = #selector(record)
        signIn.target = self
        signIn.action = #selector(toggleSignIn)
        let keysRow = NSStackView(views: [NSTextField(labelWithString: "Keys:"), keysButton, keysNote])
        let signInRow = NSStackView(views: [signIn, signInNote])
        commandButton.target = self
        commandButton.action = #selector(installCommand)
        let commandRow = NSStackView(views: [NSTextField(labelWithString: "Command line:"), commandNote, commandButton])
        let stack = NSStackView(views: [keysRow, signInRow, commandRow, extensionsView])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 14
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        window.contentView = stack
    }

    func show() {
        showKeys()
        keysNote.stringValue = ""
        signInError = nil
        commandError = nil
        showSignIn()
        window.center()
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        refreshing?.cancel()
        // They change also from a terminal, and when the service starts or loses one.
        refreshing = Task { [core, extensions] in
            await core.refresh()
            while !Task.isCancelled {
                await extensions.refresh()
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }

    /// Shows how the extensions stand now.
    func updateExtensions() {
        if extensionsView.update() { fit() }
    }

    private func fit() {
        window.setContentSize((window.contentView as? NSStackView)?.fittingSize ?? window.frame.size)
    }

    private func showKeys() {
        keysButton.title = shortcut.keys.label
    }

    private func showSignIn() {
        let status = SMAppService.mainApp.status
        signIn.state = status == .enabled ? .on : .off
        signInNote.stringValue =
            signInError ?? (status == .requiresApproval ? "Allow Grove in System Settings › General › Login Items" : "")
        showCommand()
        fit()
    }

    /// Whether each command the app installs is a link in `/usr/local/bin` to the one beside the app's `grove`.
    private static func linked(to grove: URL) -> Bool {
        GroveCommand.installed.allSatisfy { name in
            let link = URL(fileURLWithPath: "/usr/local/bin/\(name)")
            let own = grove.deletingLastPathComponent().appendingPathComponent(name)
            guard (try? FileManager.default.destinationOfSymbolicLink(atPath: link.path)) != nil else { return false }
            return link.resolvingSymlinksInPath() == own.resolvingSymlinksInPath()
        }
    }

    private func showCommand() {
        guard let grove = GroveCommand.bundled else {
            commandNote.stringValue = "Only Grove.app has a grove to install"
            commandButton.isHidden = true
            return
        }
        if Self.linked(to: grove) {
            commandNote.stringValue = "grove and upheap are installed in /usr/local/bin"
            commandButton.isHidden = true
        } else {
            let other = (try? FileManager.default.attributesOfItem(atPath: "/usr/local/bin/grove")) != nil
            commandNote.stringValue = commandError ?? (other ? "Installing replaces the grove and upheap in /usr/local/bin" : "")
            commandButton.isHidden = false
        }
    }

    @objc private func installCommand() {
        guard let grove = GroveCommand.bundled else { return }
        commandError = nil
        commandButton.isEnabled = false
        let script = GroveCommand.linkScript(grove: grove)
        DispatchQueue.global().async {
            let process = Process()
            process.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
            process.arguments = ["-e", script]
            let err = Pipe()
            process.standardError = err
            process.standardOutput = FileHandle.nullDevice
            var failure: String?
            do {
                try process.run()
                let text = String(decoding: err.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                process.waitUntilExit()
                if process.terminationStatus != 0 && !text.contains("-128") && !text.contains("User canceled") {
                    failure = text.trimmingCharacters(in: .whitespacesAndNewlines)
                }
            } catch {
                failure = error.localizedDescription
            }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.commandError = failure
                    self.commandButton.isEnabled = true
                    self.showCommand()
                    self.fit()
                }
            }
        }
    }

    @objc private func toggleSignIn() {
        signInError = nil
        do {
            if signIn.state == .on {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
        } catch {
            signInError = error.localizedDescription
        }
        showSignIn()
    }

    @objc private func record() {
        stopRecording()
        keysButton.title = "Type the new keys…"
        keysNote.stringValue = ""
        recorder = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            // Only what is typed in this window: the bar may be open meanwhile.
            let taken = MainActor.assumeIsolated {
                guard let self, event.window === self.window else { return false }
                self.take(event)
                return true
            }
            return taken ? nil : event
        }
    }

    private func take(_ event: NSEvent) {
        if event.keyCode == UInt16(kVK_Escape) {
            stopRecording()
            return
        }
        var modifiers = 0
        if event.modifierFlags.contains(.command) { modifiers |= cmdKey }
        if event.modifierFlags.contains(.option) { modifiers |= optionKey }
        if event.modifierFlags.contains(.control) { modifiers |= controlKey }
        // Shift alone would take over typing.
        guard modifiers != 0 else { return }
        if event.modifierFlags.contains(.shift) { modifiers |= shiftKey }
        let keys = Keys(
            keyCode: Int(event.keyCode), modifiers: modifiers,
            label: keyName(
                keyCode: Int(event.keyCode), modifiers: modifiers, fallback: event.charactersIgnoringModifiers ?? ""))
        let changed = shortcut.change(to: keys)
        stopRecording()
        if !changed { keysNote.stringValue = "Those keys are taken by another app" }
    }

    private func stopRecording() {
        if let recorder { NSEvent.removeMonitor(recorder) }
        recorder = nil
        showKeys()
    }

    func windowWillClose(_ notification: Notification) {
        refreshing?.cancel()
        stopRecording()
    }

    func windowDidResignKey(_ notification: Notification) {
        stopRecording()
    }
}
