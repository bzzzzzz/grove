import AppKit
import GroveCore

/// A panel that takes the keyboard without making the app active, so the app beneath stays active.
final class BarPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
}

/// The text view of the bar: its keys, and a placeholder.
final class BarTextView: NSTextView {
    var onClear: (() -> Void)?
    /// Takes the files or picture of a drop, or false.
    var onDrop: ((NSPasteboard) -> Bool)?
    /// Takes the files or picture of ⌘V, or false to paste as text.
    var onPaste: ((NSPasteboard) -> Bool)?
    var placeholder = "Write it down, or drop a file" {
        didSet { needsDisplay = true }
    }

    // The text view would insert a file's path; files and pictures go to the bar, and text to the text view.
    override func updateDragTypeRegistration() {
        super.updateDragTypeRegistration()
        registerForDraggedTypes(registeredDraggedTypes + Pasteboards.dragTypes)
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        Pasteboards.canTake(sender.draggingPasteboard) ? .copy : super.draggingEntered(sender)
    }

    override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        Pasteboards.canTake(sender.draggingPasteboard) ? .copy : super.draggingUpdated(sender)
    }

    override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool {
        Pasteboards.canTake(sender.draggingPasteboard) || super.prepareForDragOperation(sender)
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        if Pasteboards.canTake(sender.draggingPasteboard), onDrop?(sender.draggingPasteboard) == true { return true }
        return super.performDragOperation(sender)
    }

    override func paste(_ sender: Any?) {
        if onPaste?(.general) == true { return }
        super.paste(sender)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        // ⌘⌫
        if event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command, event.keyCode == 51 {
            onClear?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard string.isEmpty else { return }
        let origin = NSPoint(x: textContainerInset.width + (textContainer?.lineFragmentPadding ?? 0), y: textContainerInset.height)
        placeholder.draw(
            at: origin,
            withAttributes: [.font: font ?? .systemFont(ofSize: 15), .foregroundColor: NSColor.placeholderTextColor])
    }

    override func didChangeText() {
        super.didChangeText()
        needsDisplay = true
    }
}

/// A button that runs a closure.
final class ChipButton: NSButton {
    var onPress: (() -> Void)?

    // Also while another app has the keyboard, as it has when the bar waits in the corner.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    @objc func press() {
        onPress?()
    }
}

/// The small window a key press opens over any app. Built once; only shown and hidden.
@MainActor
final class Bar: NSObject, NSTextViewDelegate, NSWindowDelegate {
    private let core: Core
    private let panel: BarPanel
    private let textView = BarTextView()
    private let icon = NSImageView()
    private let graphLabel = NSTextField(labelWithString: "")
    private let hint = NSTextField(labelWithString: "")
    private let offerLabel = NSTextField(labelWithString: "")
    private let chips = NSStackView()
    private let chipsScroll = NSScrollView()
    private var chipsHeight: NSLayoutConstraint!
    private let noteLabel = NSTextField(labelWithString: "")
    private var shownChips: [Chip] = []
    private let closeButton = ChipButton(title: "×", target: nil, action: nil)
    /// Whether it waits in the corner for more, while the person works in another window.
    private var isWaiting = false
    /// Moves it to the corner once the mouse button is up, or closes it when nobody has come back to it.
    private var leaving: Task<Void, Never>?
    /// The pasteboard's change count when the bar last lost the keyboard, or at launch.
    private var seenCount = NSPasteboard.general.changeCount
    private var offer: String?

    /// How long it waits in the corner without use.
    private static let patience: Duration = .seconds(60)
    private static let width: CGFloat = 600
    private static let waitingWidth: CGFloat = 340

    /// Whether it is open and the keyboard is its own.
    var isInUse: Bool { panel.isVisible && panel.isKeyWindow }

    init(core: Core) {
        self.core = core
        panel = BarPanel(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 120),
            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        super.init()
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.hidesOnDeactivate = false
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.contentView = build()
        panel.delegate = self
        update()
    }

    /// Opens it, or takes the keyboard back to it where it waits.
    func show() {
        if !panel.isVisible {
            isWaiting = false
            offerCopied()
            position()
        }
        refocus()
        Task { await core.refresh() }
    }

    func close() {
        leaving?.cancel()
        seenCount = NSPasteboard.general.changeCount
        offer = nil
        isWaiting = false
        panel.orderOut(nil)
    }

    /// Offers what was copied since the bar last had the keyboard.
    private func offerCopied() {
        let pasteboard = NSPasteboard.general
        offer = pasteboard.changeCount == seenCount ? nil : Pasteboards.offer(from: pasteboard)
        update()
    }

    /// Working elsewhere keeps it, in the corner, so that things can be collected from several windows.
    func windowDidResignKey(_ notification: Notification) {
        // Closing it takes the keyboard from it too.
        guard panel.isVisible else { return }
        seenCount = NSPasteboard.general.changeCount
        leaving?.cancel()
        leaving = Task {
            do {
                // Pressing on a file in another app can make that app key before the drop, which is aimed at where the
                // bar is now: wait for the button to come up, and stay if the drop gave the keyboard back.
                if NSEvent.pressedMouseButtons & 1 != 0 {
                    try await Self.mouseUp()
                    try await Task.sleep(for: .milliseconds(250))
                }
                guard panel.isVisible, !panel.isKeyWindow else { return }
                isWaiting = true
                offer = nil
                update()
                moveToCorner()
                try await Task.sleep(for: Self.patience)
                // Something may be on its way to it.
                try await Self.mouseUp()
                try await Task.sleep(for: .milliseconds(250))
            } catch {
                return
            }
            if panel.isVisible, !panel.isKeyWindow { close() }
        }
    }

    func windowDidBecomeKey(_ notification: Notification) {
        leaving?.cancel()
        guard isWaiting else { return }
        isWaiting = false
        offerCopied()
        moveToCorner()
    }

    private static func mouseUp() async throws {
        while NSEvent.pressedMouseButtons & 1 != 0 { try await Task.sleep(for: .milliseconds(50)) }
    }

    /// Gives it the keyboard, also after a drop or a paste, so the note can be typed at once.
    private func refocus() {
        leaving?.cancel()
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(textView)
    }

    private func build() -> NSView {
        let material = BarBackground(frame: panel.frame)
        material.onDrop = { [weak self] in self?.take($0, promises: true) ?? false }
        material.material = .popover
        material.state = .active
        material.wantsLayer = true
        material.layer?.cornerRadius = 12
        material.layer?.masksToBounds = true

        textView.font = .systemFont(ofSize: 15)
        textView.drawsBackground = false
        textView.isRichText = false
        textView.allowsUndo = true
        textView.textContainerInset = NSSize(width: 8, height: 8)
        textView.isVerticallyResizable = true
        textView.autoresizingMask = .width
        textView.delegate = self
        textView.onClear = { [weak self] in self?.core.clear() }
        textView.onDrop = { [weak self] in self?.take($0, promises: true) ?? false }
        textView.onPaste = { [weak self] in
            self?.offer = nil
            self?.update()
            return self?.take($0, promises: false) ?? false
        }
        let scroll = NSScrollView()
        scroll.documentView = textView
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true

        let line = NSBox()
        line.boxType = .separator

        icon.imageScaling = .scaleProportionallyDown
        graphLabel.lineBreakMode = .byTruncatingTail
        hint.textColor = .secondaryLabelColor
        hint.setContentHuggingPriority(.required, for: .horizontal)
        offerLabel.textColor = .secondaryLabelColor
        offerLabel.setContentHuggingPriority(.required, for: .horizontal)
        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        noteLabel.textColor = .secondaryLabelColor
        noteLabel.setContentHuggingPriority(.required, for: .horizontal)
        closeButton.isBordered = false
        closeButton.toolTip = "Close and keep what is in it"
        closeButton.setAccessibilityLabel("Close")
        closeButton.setContentHuggingPriority(.required, for: .horizontal)
        closeButton.onPress = { [weak self] in self?.close() }
        closeButton.target = closeButton
        closeButton.action = #selector(ChipButton.press)
        let info = NSStackView(views: [icon, graphLabel, hint, spacer, noteLabel, offerLabel, closeButton])
        info.spacing = 6
        graphLabel.setContentHuggingPriority(.defaultLow, for: .horizontal)

        chips.spacing = 6
        chips.translatesAutoresizingMaskIntoConstraints = false
        chipsScroll.documentView = chips
        chipsScroll.drawsBackground = false
        chipsScroll.hasHorizontalScroller = true
        chipsScroll.autohidesScrollers = true
        chipsScroll.horizontalScrollElasticity = .automatic
        chipsHeight = chipsScroll.heightAnchor.constraint(equalToConstant: 0)

        for view in [chipsScroll, scroll, line, info] {
            view.translatesAutoresizingMaskIntoConstraints = false
            material.addSubview(view)
        }
        NSLayoutConstraint.activate([
            chipsScroll.topAnchor.constraint(equalTo: material.topAnchor, constant: 8),
            chipsScroll.leadingAnchor.constraint(equalTo: material.leadingAnchor, constant: 8),
            chipsScroll.trailingAnchor.constraint(equalTo: material.trailingAnchor, constant: -8),
            chipsHeight,
            chips.topAnchor.constraint(equalTo: chipsScroll.contentView.topAnchor),
            chips.leadingAnchor.constraint(equalTo: chipsScroll.contentView.leadingAnchor, constant: 4),
            chips.heightAnchor.constraint(equalToConstant: 24),
            scroll.topAnchor.constraint(equalTo: chipsScroll.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: material.leadingAnchor, constant: 8),
            scroll.trailingAnchor.constraint(equalTo: material.trailingAnchor, constant: -8),
            scroll.heightAnchor.constraint(equalToConstant: 66),
            line.topAnchor.constraint(equalTo: scroll.bottomAnchor, constant: 4),
            line.leadingAnchor.constraint(equalTo: material.leadingAnchor, constant: 12),
            line.trailingAnchor.constraint(equalTo: material.trailingAnchor, constant: -12),
            info.topAnchor.constraint(equalTo: line.bottomAnchor, constant: 8),
            info.leadingAnchor.constraint(equalTo: material.leadingAnchor, constant: 14),
            info.trailingAnchor.constraint(equalTo: material.trailingAnchor, constant: -14),
            info.bottomAnchor.constraint(equalTo: material.bottomAnchor, constant: -10),
            icon.widthAnchor.constraint(equalToConstant: 16),
        ])
        return material
    }

    /// Upper third of the screen that holds the mouse.
    private func position() {
        let mouse = NSEvent.mouseLocation
        let screen = NSScreen.screens.first { NSMouseInRect(mouse, $0.frame, false) } ?? NSScreen.main
        guard let area = screen?.visibleFrame else { return }
        panel.layoutIfNeeded()
        let size = panel.contentView?.fittingSize ?? panel.frame.size
        let frame = NSRect(
            x: area.midX - Self.width / 2, y: area.maxY - area.height / 3 - size.height / 2, width: Self.width,
            height: size.height)
        panel.setFrame(frame, display: true)
    }

    /// The top right corner of the screen it is on: small while it waits, and as wide as ever to be typed in. The right
    /// edge stays, so what is clicked there doesn't move away.
    private func moveToCorner() {
        guard let area = (panel.screen ?? NSScreen.main)?.visibleFrame else { return }
        let width = isWaiting ? Self.waitingWidth : Self.width
        let height = panel.frame.height
        let frame = NSRect(x: area.maxX - width - 12, y: area.maxY - height - 12, width: width, height: height)
        panel.setFrame(frame, display: true, animate: true)
    }

    /// Opens the bar with what was dropped on the menu bar icon, and the keyboard for the note.
    func drop(_ pasteboard: NSPasteboard) -> Bool {
        show()
        return take(pasteboard, promises: true)
    }

    /// Adds what a drop or a paste holds: files, else promised files, else a picture. False when none.
    private func take(_ pasteboard: NSPasteboard, promises: Bool) -> Bool {
        let files = Pasteboards.files(in: pasteboard)
        if !files.isEmpty {
            core.addFiles(files)
        } else if promises, !Pasteboards.promises(in: pasteboard).isEmpty {
            receive(Pasteboards.promises(in: pasteboard))
        } else if let (data, ext) = Pasteboards.picture(in: pasteboard) {
            core.addPicture(data, extension: ext)
        } else {
            return false
        }
        offer = nil
        update()
        refocus()
        return true
    }

    /// The sender writes the promised files into a folder of ours, and then they are added like any file.
    private func receive(_ receivers: [NSFilePromiseReceiver]) {
        guard let folder = core.receivingFolder() else { return }
        let mark = core.beginPending()
        var waiting = receivers.reduce(0) { $0 + max($1.fileNames.count, 1) }
        var received: [URL] = []
        for receiver in receivers {
            receiver.receivePromisedFiles(atDestination: folder, options: [:], operationQueue: .main) { url, error in
                MainActor.assumeIsolated {
                    if error == nil { received.append(url) }
                    waiting -= 1
                    guard waiting == 0 else { return }
                    // Cleared while they came: thrown away, as a copy would be.
                    guard self.core.endPending(mark) else {
                        try? FileManager.default.removeItem(at: folder)
                        return
                    }
                    let copying = self.core.addFiles(received)
                    // Closed while they came: the keyboard stays where the person is now.
                    if self.panel.isVisible { self.refocus() }
                    Task {
                        await copying.value
                        try? FileManager.default.removeItem(at: folder)
                    }
                }
            }
        }
    }

    private struct Chip: Equatable {
        var id: UUID
        var name: String
        var pending: Bool
    }

    private func showItems() {
        let chips = core.draft.items.map { Chip(id: $0.id, name: $0.name, pending: false) }
            + core.pending.map { Chip(id: $0.id, name: $0.name, pending: true) }
        let has = !chips.isEmpty
        textView.placeholder = has ? "What is it? Where does it belong?" : "Write it down, or drop a file"
        showNote(items: chips.count)
        guard chips != shownChips else { return }
        shownChips = chips
        for view in self.chips.arrangedSubviews { view.removeFromSuperview() }
        for chip in chips { self.chips.addArrangedSubview(chipView(chip)) }
        chipsHeight.constant = has ? 30 : 0
        chipsScroll.isHidden = !has
        guard panel.isVisible else { return }
        // Grow or shrink downwards, keeping the top edge.
        panel.layoutIfNeeded()
        var frame = panel.frame
        let height = panel.contentView?.fittingSize.height ?? frame.height
        frame.origin.y = frame.maxY - height
        frame.size.height = height
        panel.setFrame(frame, display: true)
    }

    /// Says what the text is, once there are items and text.
    private func showNote(items: Int) {
        let typed = !core.draft.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        noteLabel.stringValue = items > 0 && typed ? (items == 1 ? "note for 1 item" : "note for \(items) items") : ""
    }

    private func chipView(_ item: Chip) -> NSView {
        let name = NSTextField(labelWithString: item.name)
        name.lineBreakMode = .byTruncatingMiddle
        name.font = .systemFont(ofSize: 12)
        name.widthAnchor.constraint(lessThanOrEqualToConstant: 200).isActive = true
        var views: [NSView] = [name]
        if item.pending {
            name.textColor = .secondaryLabelColor
        } else {
            let remove = ChipButton(title: "×", target: nil, action: nil)
            remove.isBordered = false
            remove.onPress = { [weak self] in self?.core.removeItem(id: item.id) }
            remove.target = remove
            remove.action = #selector(ChipButton.press)
            views.append(remove)
        }
        let chip = NSStackView(views: views)
        chip.spacing = 4
        chip.edgeInsets = NSEdgeInsets(top: 2, left: 8, bottom: 2, right: 4)
        chip.wantsLayer = true
        chip.layer?.cornerRadius = 8
        chip.layer?.backgroundColor = NSColor.quaternaryLabelColor.cgColor
        return chip
    }

    func update() {
        showItems()
        offerLabel.stringValue = offer.map { "⌘V add copied \($0)" } ?? ""
        if textView.string != core.draft.text {
            textView.string = core.draft.text
            textView.needsDisplay = true
        }
        guard let name = core.graphName else {
            icon.isHidden = true
            if core.asksForGraph {
                graphLabel.stringValue = "Choose a graph with ⇥"
                graphLabel.textColor = .controlAccentColor
            } else {
                graphLabel.stringValue = "No graph yet · ⇥ choose"
                graphLabel.textColor = .labelColor
            }
            hint.stringValue = ""
            return
        }
        graphLabel.textColor = .labelColor
        // The key is the bar's only while it has the keyboard.
        hint.stringValue = isWaiting ? "" : "⇥ change"
        let destination = core.destination
        graphLabel.stringValue = "\(name) · \(destination?.text ?? "…")"
        let look: (String, NSColor)?
        switch destination {
        case .onThisMac, .staysOn: look = ("lock.fill", .systemGreen)
        case .goesTo: look = ("arrow.up.right", .systemOrange)
        case .nothingSent: look = ("minus.circle", .systemGray)
        case .unknown, nil: look = nil
        }
        icon.isHidden = look == nil
        if let (symbol, colour) = look {
            icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            icon.contentTintColor = colour
        }
    }

    func textDidChange(_ notification: Notification) {
        core.setText(textView.string)
        showNote(items: shownChips.count)
    }

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(NSResponder.insertNewline(_:)):
            if NSApp.currentEvent?.modifierFlags.contains(.shift) == true { return false }
            if core.send() { close() }
            return true
        case #selector(NSResponder.insertTab(_:)):
            Task { await core.nextGraph() }
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            close()
            return true
        default:
            return false
        }
    }
}
