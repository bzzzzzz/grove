import AppKit
import GroveCore

/// The window that says what Grove is missing, and how to put it right.
@MainActor
final class MissingWindow {
    private let core: Core
    private let window: NSWindow
    private let width: CGFloat = 460

    init(core: Core) {
        self.core = core
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: width, height: 120), styleMask: [.titled, .closable],
            backing: .buffered, defer: false)
        window.title = "What Grove is missing"
        window.isReleasedWhenClosed = false
    }

    func show() {
        update()
        window.center()
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    /// Draws what `core.missing` says now.
    func update() {
        let lines = core.missing.isEmpty ? ["Everything Grove needs is in place."] : core.missing
        let look = NSButton(title: "Look again", target: self, action: #selector(lookAgain))
        let stack = NSStackView(views: lines.map(label) + [look])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        stack.widthAnchor.constraint(equalToConstant: width).isActive = true
        window.contentView = stack
        window.setContentSize(stack.fittingSize)
    }

    private func label(_ text: String) -> NSTextField {
        let field = NSTextField(wrappingLabelWithString: text)
        field.isSelectable = true
        field.preferredMaxLayoutWidth = width - 40
        return field
    }

    @objc private func lookAgain() {
        Task {
            await core.refresh()
            update()
        }
    }
}
